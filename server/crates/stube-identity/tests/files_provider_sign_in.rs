//! The sign-in of Stube's place in the Files app and Finder (apple-files-provider): Hub asks
//! for a code and redeems it on the same device, and what comes out reaches files only.

pub mod common;

use common::device::{poll, start};
use common::oauth::{TokenAnswer, refresh};
use common::watch::{Home, assert_invalid_grant};
use http::{StatusCode, header};
use stube_identity::oauth::clients::{
    APP_CLIENT_ID as APP, FILES_PROVIDER_CLIENT_ID as FILES, TV_CLIENT_ID as TV,
    WATCH_CLIENT_ID as WATCH,
};
use stube_sdk::principal::ClientId;

/// The scopes of `answer`, sorted.
fn scopes(answer: &TokenAnswer) -> Vec<String> {
    let mut scopes: Vec<String> = answer.str("scope").split(' ').map(str::to_owned).collect();
    scopes.sort();
    scopes
}

#[tokio::test]
async fn it_cannot_start_a_request() {
    let home = Home::for_files().await;
    for scope in ["files:read", "photos:read"] {
        let answer = start(&home.tv.router, FILES, scope).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST);
        assert_eq!(answer.error(), Some("unauthorized_client"));
    }
    assert_eq!(home.codes_stored().await, 0);
}

#[tokio::test]
async fn it_gets_only_files_and_uploads() {
    let home = Home::for_files().await;
    let answer = home.redeem(&home.code().await).await;
    assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
    assert_eq!(
        scopes(&answer),
        ["core:upload", "files:read", "files:write"]
    );
    let claims = home.claims(&answer.str("access_token")).await;
    assert_eq!(claims["client_id"], FILES);
    assert_eq!(claims["hh"], home.tv.household.to_string());

    // A renewal gives the same and no more.
    let renewed = refresh(&home.tv.router, FILES, &answer.str("refresh_token")).await;
    assert_eq!(scopes(&renewed), scopes(&answer));
}

#[tokio::test]
async fn a_hub_that_only_reads_gives_only_reading() {
    let home = Home::for_files().await;
    let code = home.code().await;
    home.grant_hub(&["core:write", "files:read"]).await;
    assert_eq!(scopes(&home.redeem(&code).await), ["files:read"]);

    // Uploading needs a Hub that may do it.
    let home = Home::for_files().await;
    let code = home.code().await;
    home.grant_hub(&["files:read", "files:write"]).await;
    let answer = home.redeem(&code).await;
    assert_eq!(scopes(&answer), ["files:read", "files:write"]);

    home.grant_hub(&["core:write", "photos:read"]).await;
    let refused = home.ask(&home.hub.access).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
}

#[tokio::test]
async fn only_hub_starts_a_sign_in() {
    let home = Home::for_files().await;
    let answer = home.ask(&home.hub.access).await;
    assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.text);
    assert_eq!(answer.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(answer.body["server"], common::oauth::ISSUER);
    assert_eq!(answer.body["expires_in"], 60);
    let own = home.sign_in().await.access;
    let stored = home.codes_stored().await;

    let hub = home.principal(&home.hub.access).await;
    let other = |client: &str| hub.clone().with_client_id(ClientId::new(client));
    for (caller, access) in [
        (home.principal(&own).await, own.as_str()),
        (other("stube-web"), &home.hub.access),
        (other(WATCH), &home.hub.access),
    ] {
        let answer = home.ask_as(&caller, access).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.text);
        assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
    }
    assert_eq!(home.codes_stored().await, stored);
}

#[tokio::test]
async fn a_code_works_once() {
    let home = Home::for_files().await;
    let code = home.code().await;
    // Another client's attempt neither works nor uses it up.
    for client in [TV, WATCH] {
        assert_invalid_grant(&poll(&home.tv.router, client, &code).await);
    }
    let files = home.signed_in(&home.redeem(&code).await).await;
    assert_invalid_grant(&home.redeem(&code).await);
    assert!(home.accepted(&files.access).await);
}

#[tokio::test]
async fn a_code_of_the_watch_is_refused() {
    let home = Home::new().await;
    let code = home.code().await;
    assert_invalid_grant(&poll(&home.tv.router, FILES, &code).await);
    assert_eq!(home.redeem(&code).await.status, StatusCode::OK);
}

#[tokio::test]
async fn too_many_codes_are_refused() {
    let home = Home::for_files().await;
    for _ in 0..10 {
        home.code().await;
    }
    let refused = home.ask(&home.hub.access).await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(refused.headers.contains_key(header::RETRY_AFTER));
}

#[tokio::test]
async fn signing_out_of_hub_ends_it() {
    let home = Home::for_files().await;
    let files = home.sign_in().await;
    let hub = home.principal(&home.hub.access).await;

    let ended = home.end(&hub, &home.hub.sid).await;

    assert_eq!(ended.status, StatusCode::NO_CONTENT, "{}", ended.text);
    home.assert_ended(&files).await;
}

#[tokio::test]
async fn ending_it_keeps_hub() {
    let home = Home::for_files().await;
    let files = home.sign_in().await;
    let hub = home.principal(&home.hub.access).await;
    let listed = home.api.get(&hub, "/me/sessions").await;
    let items = listed.body["items"].as_array().unwrap();
    let shown = items.iter().find(|item| item["id"] == files.sid).unwrap();
    assert_eq!(shown["client_id"], FILES);
    assert!(listed.text.contains("Stube in Files and Finder"));

    let ended = home.end(&hub, &files.sid).await;

    assert_eq!(ended.status, StatusCode::NO_CONTENT, "{}", ended.text);
    home.assert_ended(&files).await;
    let next = refresh(&home.tv.router, APP, &home.hub.refresh).await;
    assert_eq!(next.status, StatusCode::OK, "{:?}", next.body);
}

/// Turning the place on again leaves one entry in the list of sign-ins.
#[tokio::test]
async fn a_new_one_replaces_the_last() {
    let home = Home::for_files().await;
    let first = home.sign_in().await;
    // A code nobody redeemed ends nothing.
    home.code().await;
    assert!(home.accepted(&first.access).await);

    let second = home.sign_in().await;

    home.assert_ended(&first).await;
    assert!(home.accepted(&second.access).await);
    assert!(home.accepted(&home.hub.access).await);
}

#[tokio::test]
async fn nobody_ends_that_of_another_member() {
    let home = Home::for_files().await;
    let files = home.sign_in().await;
    let bob = home.tv.fx.account("bob").await;
    home.tv.fx.member(home.tv.household, bob, "owner").await;
    let bob = home.tv.fx.principal(
        bob,
        Some((home.tv.household, stube_sdk::Role::Owner)),
        &["core:read", "core:write"],
    );

    let refused = home.end(&bob, &files.sid).await;

    assert_eq!(refused.status, StatusCode::NOT_FOUND);
    assert_eq!(refused.problem(), "urn:stube:problem:not-found");
    assert!(home.accepted(&files.access).await);
}
