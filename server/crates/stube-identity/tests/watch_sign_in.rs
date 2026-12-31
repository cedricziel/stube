//! The Watch's own sign-in (hub-watch-direct-connection): Hub asks for a code, the Watch
//! redeems it once, and what the Watch gets ends with Hub's sign-in.

pub mod common;

use common::device::{poll, start};
use common::oauth::{TokenAnswer, refresh, token_request};
use common::watch::{Home, PATH, assert_invalid_grant};
use http::{Method, StatusCode, header};
use stube_identity::oauth::clients::{
    APP_CLIENT_ID as APP, TV_CLIENT_ID as TV, WATCH_CLIENT_ID as WATCH,
};
use time::Duration;

const WATCH_SCOPES: [&str; 3] = ["calendar:read", "tasks:read", "tasks:write"];

/// The scopes of `answer`, sorted.
fn scopes(answer: &TokenAnswer) -> Vec<String> {
    let mut scopes: Vec<String> = answer.str("scope").split(' ').map(str::to_owned).collect();
    scopes.sort();
    scopes
}

#[tokio::test]
async fn the_watch_cannot_start_a_request() {
    let home = Home::new().await;
    for scope in ["tasks:read", "photos:read"] {
        let answer = start(&home.tv.router, WATCH, scope).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST);
        assert_eq!(answer.error(), Some("unauthorized_client"));
    }
    assert_eq!(home.codes_stored().await, 0);
}

#[tokio::test]
async fn the_tv_still_gets_no_tasks() {
    let home = Home::new().await;
    let answer = start(&home.tv.router, TV, "tasks:read").await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(answer.error(), Some("invalid_scope"));
}

#[tokio::test]
async fn the_watch_gets_only_tasks_and_calendar() {
    let home = Home::new().await;
    let answer = home.redeem(&home.code().await).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert_eq!(scopes(&answer), WATCH_SCOPES);
    let claims = home.claims(&answer.str("access_token")).await;
    assert_eq!(claims["client_id"], WATCH);
    assert_eq!(claims["sub"], home.tv.account.to_string());
    assert_eq!(claims["hh"], home.tv.household.to_string());
    // Nobody authenticated on the Watch.
    assert_eq!(claims["amr"], serde_json::json!(["device"]));

    // Never more than Hub has, also when Hub lost it after asking.
    let code = home.code().await;
    home.grant_hub(&["core:write", "tasks:read"]).await;
    let answer = home.redeem(&code).await;
    assert_eq!(scopes(&answer), ["tasks:read"]);

    home.grant_hub(&["core:write", "files:read"]).await;
    let refused = home.ask(&home.hub.access).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
}

/// A token that was narrowed hands on no more than it opens itself.
#[tokio::test]
async fn a_narrowed_token_hands_on_no_more() {
    for (scope, handed_on) in [
        ("core:write tasks:read", Some("tasks:read")),
        ("core:write", None),
    ] {
        let home = Home::new().await;
        let form = [
            ("grant_type", "refresh_token"),
            ("client_id", APP),
            ("refresh_token", home.hub.refresh.as_str()),
            ("scope", scope),
        ];
        let narrowed = token_request(&home.tv.router, &form, None).await;

        let asked = home.ask(&narrowed.str("access_token")).await;

        let Some(handed_on) = handed_on else {
            assert_eq!(asked.status, StatusCode::FORBIDDEN, "{}", asked.text);
            assert_eq!(home.codes_stored().await, 0);
            continue;
        };
        let answer = home.redeem(asked.body["code"].as_str().unwrap()).await;
        assert_eq!(scopes(&answer), [handed_on]);
    }
}

#[tokio::test]
async fn a_missing_module_is_left_out() {
    let home = Home::with_modules(&["tasks"]).await;
    let answer = home.redeem(&home.code().await).await;
    assert_eq!(scopes(&answer), ["tasks:read", "tasks:write"]);
}

#[tokio::test]
async fn only_hub_starts_a_sign_in() {
    let home = Home::new().await;
    let answer = home.ask(&home.hub.access).await;
    assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.text);
    assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(answer.body["server"], common::oauth::ISSUER);
    assert_eq!(answer.body["expires_in"], 60);
    let watch = home
        .redeem(answer.body["code"].as_str().unwrap())
        .await
        .str("access_token");
    let stored = home.codes_stored().await;

    let hub = home.principal(&home.hub.access).await;
    let other = |client: &str| {
        hub.clone()
            .with_client_id(stube_sdk::principal::ClientId::new(client))
    };
    let refused = [
        (home.principal(&watch).await, watch.as_str()),
        (other("stube-web"), &home.hub.access),
        (other(TV), &home.hub.access),
        (other("a-tool"), &home.hub.access),
    ];
    for (caller, access) in refused {
        let answer = home.ask_as(&caller, access).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.text);
        assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
    }
    assert_eq!(home.codes_stored().await, stored);
}

#[tokio::test]
async fn a_code_works_once() {
    let home = Home::new().await;
    let code = home.code().await;
    // Another client's attempt neither works nor uses it up.
    assert_invalid_grant(&poll(&home.tv.router, TV, &code).await);
    let watch = home.signed_in(&home.redeem(&code).await).await;

    assert_invalid_grant(&home.redeem(&code).await);

    assert!(home.accepted(&watch.access).await);
    let next = refresh(&home.tv.router, WATCH, &watch.refresh).await;
    assert_eq!(next.status, StatusCode::OK, "{:?}", next.body);
}

#[tokio::test]
async fn a_code_expires_after_a_minute() {
    let home = Home::new().await;
    let (in_time, late) = (home.code().await, home.code().await);
    home.tv.fx.clock.advance(Duration::seconds(59));
    assert_eq!(home.redeem(&in_time).await.status, StatusCode::OK);
    home.tv.fx.clock.advance(Duration::seconds(1));
    assert_invalid_grant(&home.redeem(&late).await);
}

#[tokio::test]
async fn a_retry_makes_a_new_code() {
    let route = stube_identity::api::routes(&stube_identity::api::ApiHandle::default())
        .into_iter()
        .find(|route| route.path == PATH && route.method == Method::POST)
        .unwrap();
    // The gateway keeps no copy of the answer, so a retry runs again.
    assert_eq!(route.meta.idempotency, stube_sdk::IdempotencyMode::None);

    let home = Home::new().await;
    assert_ne!(home.code().await, home.code().await);
}

#[tokio::test]
async fn too_many_codes_are_refused() {
    let home = Home::new().await;
    for _ in 0..10 {
        home.code().await;
    }
    let refused = home.ask(&home.hub.access).await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(refused.headers.contains_key(header::RETRY_AFTER));
}

#[tokio::test]
async fn lost_access_kills_the_code() {
    // Hub signs out.
    let home = Home::new().await;
    let code = home.code().await;
    let hub = home.principal(&home.hub.access).await;
    let ended = home.end(&hub, &home.hub.sid).await;
    assert_eq!(ended.status, StatusCode::NO_CONTENT, "{}", ended.text);
    assert_invalid_grant(&home.redeem(&code).await);

    // Hub moves to another household.
    let home = Home::new().await;
    let code = home.code().await;
    let cabin = home.tv.fx.household("Cabin").await;
    home.tv.fx.member(cabin, home.tv.account, "member").await;
    home.switch(cabin).await;
    assert_invalid_grant(&home.redeem(&code).await);

    for sql in [
        "DELETE FROM core.memberships",
        "UPDATE core.accounts SET status = 'disabled'",
    ] {
        let home = Home::new().await;
        let code = home.code().await;
        home.execute(sql).await;
        assert_invalid_grant(&home.redeem(&code).await);
    }
}

/// Somebody else may hold the token whose reply Hub never got.
#[tokio::test]
async fn a_refresh_retry_kills_the_code() {
    let home = Home::new().await;
    home.tv.fx.clock.advance(Duration::seconds(5));
    let rotated = refresh(&home.tv.router, APP, &home.hub.refresh).await;
    let code = home.code_of(&rotated.str("access_token")).await;
    home.tv.fx.clock.advance(Duration::seconds(5));

    let retried = refresh(&home.tv.router, APP, &home.hub.refresh).await;

    assert_eq!(retried.status, StatusCode::OK, "{:?}", retried.body);
    assert_invalid_grant(&home.redeem(&code).await);
    let code = home.code_of(&retried.str("access_token")).await;
    assert_eq!(home.redeem(&code).await.status, StatusCode::OK);
}

#[tokio::test]
async fn signing_out_of_hub_ends_the_watch() {
    let home = Home::new().await;
    let watch = home.sign_in().await;
    let hub = home.principal(&home.hub.access).await;

    let ended = home.end(&hub, &home.hub.sid).await;

    assert_eq!(ended.status, StatusCode::NO_CONTENT, "{}", ended.text);
    home.assert_ended(&watch).await;
}

#[tokio::test]
async fn switching_households_ends_the_watch() {
    let home = Home::new().await;
    let watch = home.sign_in().await;
    let cabin = home.tv.fx.household("Cabin").await;
    home.tv.fx.member(cabin, home.tv.account, "member").await;

    home.switch(cabin).await;

    home.assert_ended(&watch).await;
}

#[tokio::test]
async fn ending_the_watch_keeps_hub() {
    let home = Home::new().await;
    let watch = home.sign_in().await;
    let hub = home.principal(&home.hub.access).await;
    let listed = home.api.get(&hub, "/me/sessions").await;
    let items = listed.body["items"].as_array().unwrap();
    let shown = items.iter().find(|item| item["id"] == watch.sid).unwrap();
    assert_eq!(shown["client_id"], WATCH);
    assert!(listed.text.contains("Stube on Apple Watch"));

    let ended = home.end(&hub, &watch.sid).await;

    assert_eq!(ended.status, StatusCode::NO_CONTENT, "{}", ended.text);
    home.assert_ended(&watch).await;
    assert!(home.accepted(&home.hub.access).await);
    let next = refresh(&home.tv.router, APP, &home.hub.refresh).await;
    assert_eq!(next.status, StatusCode::OK, "{:?}", next.body);
}

#[tokio::test]
async fn nobody_ends_the_watch_of_another_member() {
    let home = Home::new().await;
    let watch = home.sign_in().await;
    let bob = home.tv.fx.account("bob").await;
    home.tv.fx.member(home.tv.household, bob, "owner").await;
    let bob = home.tv.fx.principal(
        bob,
        Some((home.tv.household, stube_sdk::Role::Owner)),
        &["core:read", "core:write"],
    );

    let refused = home.end(&bob, &watch.sid).await;

    assert_eq!(refused.status, StatusCode::NOT_FOUND);
    assert_eq!(refused.problem(), "urn:stube:problem:not-found");
    assert!(home.accepted(&watch.access).await);
}
