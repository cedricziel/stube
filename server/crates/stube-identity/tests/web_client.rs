//! The web desktop's client `stube-web` (client-architecture amendments I1
//! and I2): preregistered, confidential, reachable only in process through
//! `stube_identity::web::WebTokenService`.

pub mod common;

use common::Fixture;
use common::oauth::{
    Browser, ISSUER, TOOL, TOOL_REDIRECT, VERIFIER, WEB, WEB_REDIRECT, claims, code_for,
    dynamic_client, exchange, web_client,
};
use http::StatusCode;
use stube_identity::oauth::clients::{ClientError, ClientKind, Clients, WEB_CLIENT_ID};
use stube_identity::web::WebTokenError;

/// A signed-in member of a household with the first-party clients seeded.
async fn member(fx: &Fixture) -> (Browser, stube_sdk::HouseholdId, stube_sdk::AccountId) {
    web_client(fx).await;
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, "member").await;
    let mut browser = Browser::new(fx);
    browser.sign_in(fx, account).await;
    (browser, household, account)
}

#[tokio::test]
async fn stube_web_shows_continue_as_page() {
    let fx = Fixture::new().await;
    let (browser, _, _) = member(&fx).await;
    assert_eq!(WEB, WEB_CLIENT_ID);
    assert_eq!(WEB_REDIRECT, format!("{ISSUER}/bff/callback"));

    let page = browser
        .authorize(&common::oauth::params(
            WEB,
            WEB_REDIRECT,
            "openid core:read offline_access",
        ))
        .await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert!(page.body.contains("Continue as alice"), "{}", page.body);
    // First-party: no scope list to consent to.
    assert!(!page.body.contains("See your household"), "{}", page.body);
}

#[tokio::test]
async fn stube_web_code_rejected_on_http_token_endpoint() {
    let fx = Fixture::new().await;
    let (browser, household, _) = member(&fx).await;
    let router = fx.token_endpoint().await;
    let code = code_for(&browser, WEB, WEB_REDIRECT, "core:read", household, &[]).await;

    let answer = exchange(&router, WEB, WEB_REDIRECT, &code).await;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{:?}", answer.body);
    assert_eq!(answer.error(), Some("invalid_client"));

    // The code was not consumed: the in-process service still redeems it.
    let grant = fx
        .web_token_service()
        .await
        .exchange_code(&code, VERIFIER)
        .await
        .unwrap();
    assert_eq!(grant.household, Some(household));
}

#[tokio::test]
async fn stube_web_cannot_be_deleted() {
    let fx = Fixture::new().await;
    web_client(&fx).await;
    let clients = Clients::new(fx.db().clone(), fx.clock.clone());
    let client = clients.get(WEB_CLIENT_ID).await.unwrap().unwrap();
    assert_eq!(client.kind, ClientKind::FirstParty);
    assert_eq!(client.redirect_uris, [WEB_REDIRECT]);
    assert_ne!(client.auth_method, "none", "a confidential client");
    assert!(matches!(
        clients.delete(WEB_CLIENT_ID).await,
        Err(ClientError::FirstParty)
    ));
    assert!(clients.get(WEB_CLIENT_ID).await.unwrap().is_some());
}

#[tokio::test]
async fn code_exchange_matches_http_grant_claims() {
    let fx = Fixture::new().await;
    let (browser, household, account) = member(&fx).await;
    dynamic_client(&fx).await;
    let router = fx.token_endpoint().await;
    let scope = "openid core:read core:write core:admin offline_access";
    let nonce = [("nonce", "n-0S6_WzA2Mj")];

    let code = code_for(&browser, WEB, WEB_REDIRECT, scope, household, &nonce).await;
    let grant = fx
        .web_token_service()
        .await
        .exchange_code(&code, VERIFIER)
        .await
        .unwrap();
    let tool_code = code_for(&browser, TOOL, TOOL_REDIRECT, scope, household, &[]).await;
    let http = exchange(&router, TOOL, TOOL_REDIRECT, &tool_code).await;
    assert_eq!(http.status, StatusCode::OK, "{:?}", http.body);

    let jwks = fx.jwks().await;
    let (web, alg) = claims(grant.access_token.expose(), &jwks);
    let (tool, _) = claims(&http.str("access_token"), &jwks);
    assert_eq!(alg, "EdDSA");
    for claim in ["iss", "sub", "aud", "hh", "kind", "scope", "auth_time"] {
        assert_eq!(web[claim], tool[claim], "{claim}");
    }
    assert_eq!(web["client_id"], WEB);
    assert_eq!(web["sid"], grant.sid.to_string());
    // A member: `core:admin` is left out, as over HTTP.
    assert_eq!(
        grant.scopes,
        ["openid", "core:read", "core:write", "offline_access"]
    );
    assert_eq!(grant.account, account);
    assert_eq!(grant.nonce.as_deref(), Some("n-0S6_WzA2Mj"));
    assert!(
        grant
            .refresh_token
            .unwrap()
            .expose()
            .starts_with("stube_rt_")
    );
    assert_eq!(grant.expires_in, 600);

    // Single use, as over HTTP.
    let again = fx
        .web_token_service()
        .await
        .exchange_code(&code, VERIFIER)
        .await;
    assert!(
        matches!(again, Err(WebTokenError::InvalidGrant(_))),
        "{again:?}"
    );
}

#[tokio::test]
async fn exchange_code_refuses_other_clients_codes_and_wrong_verifiers() {
    let fx = Fixture::new().await;
    let (browser, household, _) = member(&fx).await;
    dynamic_client(&fx).await;
    let service = fx.web_token_service().await;

    let tool_code = code_for(&browser, TOOL, TOOL_REDIRECT, "core:read", household, &[]).await;
    let refused = service.exchange_code(&tool_code, VERIFIER).await;
    assert!(
        matches!(refused, Err(WebTokenError::InvalidGrant(_))),
        "{refused:?}"
    );

    let code = code_for(&browser, WEB, WEB_REDIRECT, "core:read", household, &[]).await;
    let wrong = "x".repeat(43);
    let refused = service.exchange_code(&code, &wrong).await;
    assert!(
        matches!(refused, Err(WebTokenError::InvalidGrant(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn exchange_code_refuses_mcp_codes() {
    let fx = Fixture::new().await;
    let (browser, household, _) = member(&fx).await;
    let mcp = [("resource", "https://home.example/mcp")];
    let code = code_for(&browser, WEB, WEB_REDIRECT, "core:read", household, &mcp).await;
    let refused = fx
        .web_token_service()
        .await
        .exchange_code(&code, VERIFIER)
        .await;
    assert!(
        matches!(refused, Err(WebTokenError::InvalidGrant(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn stube_web_redirect_matches_exactly_on_loopback() {
    let fx = Fixture::new().await;
    let clients = Clients::new(fx.db().clone(), fx.clock.clone());
    clients
        .seed_first_party(&"http://127.0.0.1:8080".parse().unwrap())
        .await
        .unwrap();
    let web = clients.get(WEB_CLIENT_ID).await.unwrap().unwrap();
    assert!(web.redirect_matches("http://127.0.0.1:8080/bff/callback"));
    assert!(!web.redirect_matches("http://127.0.0.1:9999/bff/callback"));
}
