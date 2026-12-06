//! The consent page of third-party clients and the grants it records.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use http::StatusCode;
use stube_sdk::HouseholdId;

use common::Fixture;
use common::oauth::{Browser, TOOL, TOOL_REDIRECT, codes, dynamic_client, params};

async fn signed_in_member(fx: &Fixture) -> (Browser, HouseholdId) {
    dynamic_client(fx).await;
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, "member").await;
    let mut browser = Browser::new(fx);
    browser.sign_in(fx, account).await;
    (browser, household)
}

async fn grants(fx: &Fixture) -> Vec<Vec<String>> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let rows = sqlx::query_scalar("SELECT scopes FROM core.consent_grants")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    rows
}

#[tokio::test]
async fn scope_beyond_grant_prompts_again() {
    let fx = Fixture::new().await;
    let (browser, household) = signed_in_member(&fx).await;

    let page = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains("Allow Tool?"));
    assert!(page.body.contains("tool.example"));
    assert!(page.body.contains("(unverified)"));
    assert!(page.body.contains("Home"));
    assert!(page.body.contains("See your files"));
    let answer = browser.decide(&page, "allow", None).await;
    assert!(answer.param("code").is_some());
    assert_eq!(grants(&fx).await, [vec!["files:read".to_owned()]]);
    assert_eq!(codes(&fx).await[0].household, Some(household.uuid()));

    // Within the grant: a code without a page.
    let again = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;
    assert!(again.param("code").is_some(), "{:?}", again.location);

    // A grant says nothing about `/mcp`: that asks again.
    let mut mcp = params(TOOL, TOOL_REDIRECT, "files:read");
    mcp.push(("resource", "https://home.example/mcp"));
    assert_eq!(browser.authorize(&mcp).await.status, StatusCode::OK);

    // prompt=consent asks anyway.
    let mut forced = params(TOOL, TOOL_REDIRECT, "files:read");
    forced.push(("prompt", "consent"));
    assert_eq!(browser.authorize(&forced).await.status, StatusCode::OK);

    // Beyond the grant: the page again, listing the new scope.
    let page = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "files:read files:write"))
        .await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains("Change your files"));
    let mut silent = params(TOOL, TOOL_REDIRECT, "files:read files:write");
    silent.push(("prompt", "none"));
    let answer = browser.authorize(&silent).await;
    assert_eq!(answer.param("error").as_deref(), Some("consent_required"));

    browser.decide(&page, "allow", None).await;
    assert_eq!(
        grants(&fx).await,
        [vec!["files:read".to_owned(), "files:write".to_owned()]]
    );
}

#[tokio::test]
async fn deny_redirects_access_denied() {
    let fx = Fixture::new().await;
    let (browser, _) = signed_in_member(&fx).await;

    let page = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "openid files:read"))
        .await;
    let answer = browser.decide(&page, "deny", None).await;
    assert!(
        answer
            .location
            .as_deref()
            .unwrap()
            .starts_with(TOOL_REDIRECT)
    );
    assert_eq!(answer.param("error").as_deref(), Some("access_denied"));
    assert_eq!(grants(&fx).await, Vec::<Vec<String>>::new());
    assert_eq!(codes(&fx).await.len(), 0);
}

#[tokio::test]
async fn unknown_scope_is_invalid_scope() {
    let fx = Fixture::new().await;
    let (browser, _) = signed_in_member(&fx).await;

    for scope in ["photos:read", "files:delete", "everything"] {
        let answer = browser.authorize(&params(TOOL, TOOL_REDIRECT, scope)).await;
        assert_eq!(
            answer.param("error").as_deref(),
            Some("invalid_scope"),
            "{scope}"
        );
    }
}

#[tokio::test]
async fn consent_form_needs_the_session_csrf_and_origin() {
    let fx = Fixture::new().await;
    let (browser, _) = signed_in_member(&fx).await;
    let page = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;
    assert_eq!(page.status, StatusCode::OK);
    // The form's answer redirects to the client, so `form-action` allows it.
    assert!(
        page.csp
            .contains("form-action 'self' https://tool.example;"),
        "{}",
        page.csp
    );
    assert!(page.csp.contains("frame-ancestors 'none'"));

    // Another browser's session cannot answer it.
    let account = fx.account("mallory").await;
    let mut other = Browser::new(&fx);
    other.sign_in(&fx, account).await;
    let answer = other.decide(&page, "allow", None).await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    assert_eq!(codes(&fx).await.len(), 0);
}
