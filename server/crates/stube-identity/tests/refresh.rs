//! The `refresh_token` grant: rotation, reuse detection, client binding
//! and the membership check.

pub mod common;

use common::Fixture;
use common::oauth::{
    Browser, TOOL, TOOL_REDIRECT, code_for, dynamic_client, exchange, oauth_post, refresh,
    web_client,
};
use http::StatusCode;
use stube_identity::oauth::clients::{APP_CLIENT_ID, CLI_CLIENT_ID};

/// A member's refresh token from `TOOL`, and the token endpoint.
struct Setup {
    fx: Fixture,
    household: stube_sdk::HouseholdId,
    account: stube_sdk::AccountId,
    router: axum::Router,
    refresh_token: String,
}

async fn setup() -> Setup {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    web_client(&fx).await;
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, "member").await;
    let mut browser = Browser::new(&fx);
    browser.sign_in(&fx, account).await;
    let router = fx.token_endpoint().await;
    let code = code_for(
        &browser,
        TOOL,
        TOOL_REDIRECT,
        "core:read offline_access",
        household,
        &[],
    )
    .await;
    let answer = exchange(&router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    Setup {
        refresh_token: answer.str("refresh_token"),
        fx,
        household,
        account,
        router,
    }
}

#[tokio::test]
async fn normal_rotation_replaces_the_token() {
    let s = setup().await;
    let next = refresh(&s.router, TOOL, &s.refresh_token).await;
    assert_eq!(next.status, StatusCode::OK, "{:?}", next.body);
    assert!(next.body["access_token"].is_string());
    let rotated = next.str("refresh_token");
    assert_ne!(rotated, s.refresh_token);
    let again = refresh(&s.router, TOOL, &rotated).await;
    assert_eq!(again.status, StatusCode::OK, "{:?}", again.body);
}

#[tokio::test]
async fn concurrent_refreshes_leave_one_live_token() {
    let s = setup().await;
    let (a, b) = tokio::join!(
        refresh(&s.router, TOOL, &s.refresh_token),
        refresh(&s.router, TOOL, &s.refresh_token),
    );
    assert_eq!((a.status, b.status), (StatusCode::OK, StatusCode::OK));
    let mut live = 0;
    for answer in [&a, &b] {
        let form = [("client_id", TOOL), ("token", &answer.str("refresh_token"))];
        let state = oauth_post(&s.router, "/oauth/introspect", &form, None).await;
        live += i32::from(state.body["active"] == true);
    }
    assert_eq!(live, 1);
    // The later one counts as a retry and discarded the other's token, so using both is reuse.
    for answer in [&a, &b] {
        refresh(&s.router, TOOL, &answer.str("refresh_token")).await;
    }
    for answer in [&a, &b] {
        let after = refresh(&s.router, TOOL, &answer.str("refresh_token")).await;
        assert_eq!(after.error(), Some("invalid_grant"));
    }
}

#[tokio::test]
async fn reuse_of_rotated_token_revokes_family() {
    let s = setup().await;
    let next = refresh(&s.router, TOOL, &s.refresh_token).await;
    assert_eq!(next.status, StatusCode::OK);
    s.fx.clock.advance_secs(60);
    let reuse = refresh(&s.router, TOOL, &s.refresh_token).await;
    assert_eq!(reuse.status, StatusCode::BAD_REQUEST);
    assert_eq!(reuse.error(), Some("invalid_grant"));
    let newest = refresh(&s.router, TOOL, &next.str("refresh_token")).await;
    assert_eq!(newest.error(), Some("invalid_grant"));
    let mut tx = s.fx.db().instance_tx().await.unwrap();
    let revoked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.revoked_sids r JOIN core.refresh_families f ON f.id = r.sid \
         WHERE f.revoked_at IS NOT NULL",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(revoked, 1);
}

#[tokio::test]
async fn refresh_by_another_client_leaves_token_valid() {
    let s = setup().await;
    let foreign = refresh(&s.router, APP_CLIENT_ID, &s.refresh_token).await;
    assert_eq!(foreign.status, StatusCode::BAD_REQUEST);
    assert_eq!(foreign.error(), Some("invalid_grant"));
    let own = refresh(&s.router, TOOL, &s.refresh_token).await;
    assert_eq!(own.status, StatusCode::OK, "{:?}", own.body);
}

#[tokio::test]
async fn removed_member_cannot_refresh() {
    let s = setup().await;
    let mut tx = s.fx.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2")
        .bind(s.household)
        .bind(s.account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let answer = refresh(&s.router, TOOL, &s.refresh_token).await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(answer.error(), Some("invalid_grant"));
    // Revoked: a restored membership does not bring the family back.
    s.fx.member(s.household, s.account, "member").await;
    let answer = refresh(&s.router, TOOL, &s.refresh_token).await;
    assert_eq!(answer.error(), Some("invalid_grant"));
}

#[tokio::test]
async fn idle_refresh_token_expires() {
    let s = setup().await;
    s.fx.clock.advance(time::Duration::days(31));
    let answer = refresh(&s.router, TOOL, &s.refresh_token).await;
    assert_eq!(answer.error(), Some("invalid_grant"));
    // An expired token is refused as it is: not rotated, family not revoked.
    let mut tx = s.fx.db().instance_tx().await.unwrap();
    let (rotated, revoked): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM core.refresh_tokens WHERE rotated_at IS NOT NULL), \
                (SELECT count(*) FROM core.refresh_families WHERE revoked_at IS NOT NULL)",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!((rotated, revoked), (0, 0));
}

#[tokio::test]
async fn third_party_without_offline_access_gets_no_refresh_token() {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, "member").await;
    let mut browser = Browser::new(&fx);
    browser.sign_in(&fx, account).await;
    let router = fx.token_endpoint().await;
    let code = code_for(&browser, TOOL, TOOL_REDIRECT, "core:read", household, &[]).await;
    let answer = exchange(&router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(answer.status, StatusCode::OK);
    assert!(answer.body.get("refresh_token").is_none());
}

#[tokio::test]
async fn unregistered_grant_is_unauthorized_client_before_its_parameters() {
    let fx = Fixture::new().await;
    web_client(&fx).await;
    let router = fx.token_endpoint().await;
    // `stube-cli` is registered for no grant; the missing `refresh_token`
    // is not what the answer reports.
    let answer = common::oauth::token_request(
        &router,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", CLI_CLIENT_ID),
        ],
        None,
    )
    .await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{:?}", answer.body);
    assert_eq!(answer.error(), Some("unauthorized_client"));
}

#[tokio::test]
async fn refresh_and_reuse_need_one_database_connection() {
    let mut s = setup().await;
    s.fx.narrow();
    let router = s.fx.token_endpoint().await;
    let next = refresh(&router, TOOL, &s.refresh_token).await;
    assert_eq!(next.status, StatusCode::OK, "{:?}", next.body);
    // Later than a retry after a lost reply is taken as one.
    s.fx.clock.advance_secs(60);
    let reused = refresh(&router, TOOL, &s.refresh_token).await;
    assert_eq!(reused.error(), Some("invalid_grant"), "{:?}", reused.body);
    let after = refresh(&router, TOOL, &next.str("refresh_token")).await;
    assert_eq!(after.error(), Some("invalid_grant"), "{:?}", after.body);
}
