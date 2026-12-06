//! `/api/v1/me/sessions` and the web desktop (client-architecture amendment
//! I4): a web session is listed as its `stube-web` grant, and deleting that
//! grant revokes the family, so the web session ends at its next refresh
//! and its access tokens stop at once.

pub mod common;

use common::Fixture;
use common::oauth::{VERIFIER, WEB, WEB_REDIRECT, assert_invalid_grant, code_for, web_member};
use http::{Method, StatusCode};
use stube_identity::tokens::verify::Resource;

#[tokio::test]
async fn web_grant_listed_and_deletable() {
    let fx = Fixture::new().await;
    let (browser, household, account) = web_member(&fx).await;
    let scope = "openid offline_access core:read core:write";
    let code = code_for(&browser, WEB, WEB_REDIRECT, scope, household, &[]).await;
    let service = fx.web_token_service().await;
    let grant = service.exchange_code(&code, VERIFIER).await.unwrap();
    let refresh_token = grant.refresh_token.unwrap();
    // The principal the gateway builds for the web session's requests.
    let verifier = fx.token_verifier(Resource::Api);
    let principal = verifier.verify(grant.access_token.expose()).await.unwrap();
    let api = fx.api().await;

    let listed = api.get(&principal, "/me/sessions").await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text);
    let items = listed.body["items"].as_array().unwrap();
    let web: Vec<_> = items.iter().filter(|i| i["client_id"] == WEB).collect();
    assert_eq!(web.len(), 1, "{}", listed.text);
    let web = web[0];
    assert_eq!(web["type"], "grant");
    assert_eq!(web["id"], grant.sid.to_string());
    assert_eq!(web["household_id"], household.to_string());
    assert_eq!(web["household"], "Home");
    assert_eq!(web["current"], true);

    let ended = api
        .send(
            &principal,
            Method::DELETE,
            &format!("/me/sessions/{}", grant.sid),
            None,
            &[],
        )
        .await;
    assert_eq!(ended.status, StatusCode::NO_CONTENT, "{}", ended.text);

    // The family is revoked: the next refresh fails, and the access token
    // stops at once.
    assert_invalid_grant(&service.refresh(refresh_token.expose()).await);
    assert!(verifier.verify(grant.access_token.expose()).await.is_err());
    let listed = api
        .get(
            &fx.principal(account, None, &["openid", "core:read"]),
            "/me/sessions",
        )
        .await;
    let items = listed.body["items"].as_array().unwrap();
    assert!(
        !items.iter().any(|i| i["client_id"] == WEB),
        "{}",
        listed.text
    );
}
