//! The consent page of third-party clients and the grants it records.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use http::StatusCode;
use stube_sdk::HouseholdId;

use common::Fixture;
use common::consent::{Answering, READ_TOOL, Spy, WRITE_TOOL, approvals};
use common::oauth::{Browser, TOOL, TOOL_REDIRECT, codes, dynamic_client, params, web_client};
use stube_identity::oauth::clients::{APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT};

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

/// The `/mcp` resource of the test instance.
const MCP: &str = "https://home.example/mcp";

fn mcp_params<'a>(client: &'a str, redirect: &'a str, scope: &'a str) -> Vec<(&'a str, &'a str)> {
    let mut request = params(client, redirect, scope);
    request.push(("resource", MCP));
    request
}

#[tokio::test]
async fn mcp_sections_rendered_and_granted_atomically() {
    let fx = Fixture::new().await;
    let spy = Spy::attach(&fx).await;
    let (browser, household) = signed_in_member(&fx).await;

    let page = browser
        .authorize(&mcp_params(TOOL, TOOL_REDIRECT, "files:read files:write"))
        .await;

    // The page names every tool the scopes expose and what each can do, and
    // offers the extension's choice; nothing is stored until the person answers.
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert!(page.body.contains(READ_TOOL), "{}", page.body);
    assert!(page.body.contains(WRITE_TOOL), "{}", page.body);
    assert!(page.body.contains("deletes data"));
    assert!(page.body.contains("Allow unattended writes"));
    assert_eq!(spy.granted_calls(), 0);
    assert_eq!(approvals(&fx).await.len(), 0);
    assert_eq!(grants(&fx).await.len(), 0);

    let field = format!("choice.{household}.unattended_writes");
    let answer = browser
        .decide_with(&page, "allow", None, &[(field.as_str(), "on")])
        .await;

    assert!(answer.param("code").is_some(), "{:?}", answer.location);
    assert_eq!(
        grants(&fx).await,
        [vec!["files:read".to_owned(), "files:write".to_owned()]]
    );
    assert_eq!(
        approvals(&fx).await,
        [(
            TOOL.to_owned(),
            vec!["files:read".to_owned(), "files:write".to_owned()],
            vec![READ_TOOL.to_owned(), WRITE_TOOL.to_owned()],
            true
        )]
    );
    assert_eq!(spy.granted_calls(), 1);
    assert_eq!(codes(&fx).await[0].household, Some(household.uuid()));
}

#[tokio::test]
async fn unchecked_choice_is_off_and_forged_choices_are_ignored() {
    let fx = Fixture::new().await;
    Spy::attach(&fx).await;
    let (browser, _) = signed_in_member(&fx).await;
    let page = browser
        .authorize(&mcp_params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;

    // A choice of another household and an unknown choice name change nothing.
    let other = format!("choice.{}.unattended_writes", HouseholdId::new());
    let answer = browser
        .decide_with(
            &page,
            "allow",
            None,
            &[(other.as_str(), "on"), ("unattended_writes", "on")],
        )
        .await;

    assert!(answer.param("code").is_some());
    assert!(!approvals(&fx).await[0].3);
}

#[tokio::test]
async fn missing_mcp_approval_forces_consent() {
    let fx = Fixture::new().await;
    let spy = Spy::attach(&fx).await;
    let (browser, _) = signed_in_member(&fx).await;
    // An `/api` grant exists; it says nothing about `/mcp`.
    let page = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;
    browser.decide(&page, "allow", None).await;
    assert_eq!(approvals(&fx).await.len(), 0);

    let request = mcp_params(TOOL, TOOL_REDIRECT, "files:read");
    let page = browser.authorize(&request).await;
    assert_eq!(page.status, StatusCode::OK, "{:?}", page.location);
    assert!(page.body.contains(READ_TOOL));
    let mut silent = request.clone();
    silent.push(("prompt", "none"));
    let answer = browser.authorize(&silent).await;
    assert_eq!(answer.param("error").as_deref(), Some("consent_required"));
    assert_eq!(approvals(&fx).await.len(), 0);
    assert_eq!(spy.granted_calls(), 0);

    // Answering records the approval beside the grant.
    browser.decide(&page, "allow", None).await;
    assert_eq!(approvals(&fx).await.len(), 1);
}

#[tokio::test]
async fn first_party_client_is_asked_for_the_mcp_approval_too() {
    let fx = Fixture::new().await;
    let spy = Spy::attach(&fx).await;
    web_client(&fx).await;
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, "member").await;
    let mut browser = Browser::new(&fx);
    browser.sign_in(&fx, account).await;

    let page = browser
        .authorize(&mcp_params(
            APP_CLIENT_ID,
            APP_PRIVATE_USE_REDIRECT,
            "files:read",
        ))
        .await;
    assert_eq!(page.status, StatusCode::OK, "{:?}", page.location);
    assert!(page.body.contains(READ_TOOL));
    let answer = browser.decide(&page, "allow", None).await;

    assert!(answer.param("code").is_some());
    // A first-party client has no consent grant; its approval is still recorded.
    assert_eq!(grants(&fx).await.len(), 0);
    assert_eq!(approvals(&fx).await[0].0, APP_CLIENT_ID);
    assert_eq!(spy.granted_calls(), 1);
}

#[tokio::test]
async fn failed_on_granted_stores_no_grant() {
    let fx = Fixture::new().await;
    let spy = Spy::attach(&fx).await;
    spy.fail_after_insert
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let (browser, _) = signed_in_member(&fx).await;
    let page = browser
        .authorize(&mcp_params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;

    let answer = browser.decide(&page, "allow", None).await;

    assert_eq!(answer.param("error").as_deref(), Some("server_error"));
    assert!(answer.param("code").is_none());
    // The approval was inserted before the failure; it rolled back with the grant.
    assert_eq!(spy.granted_calls(), 1);
    assert_eq!(grants(&fx).await.len(), 0);
    assert_eq!(approvals(&fx).await.len(), 0);
    assert_eq!(codes(&fx).await.len(), 0);
}

#[tokio::test]
async fn api_consent_never_touches_the_mcp_extension() {
    let fx = Fixture::new().await;
    let spy = Spy::attach(&fx).await;
    let (browser, _) = signed_in_member(&fx).await;
    let page = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;
    assert!(!page.body.contains(READ_TOOL));

    let answer = browser.decide(&page, "allow", None).await;

    assert!(answer.param("code").is_some());
    assert_eq!(spy.granted_calls(), 0);
    assert_eq!(approvals(&fx).await.len(), 0);
}

/// Alice, signed in, a member of "Home" and "Cabin".
async fn member_of_two(fx: &Fixture) -> (Browser, HouseholdId, HouseholdId) {
    dynamic_client(fx).await;
    let home = fx.household("Home").await;
    let cabin = fx.household("Cabin").await;
    let account = fx.account("alice").await;
    fx.member(home, account, "member").await;
    fx.member(cabin, account, "member").await;
    let mut browser = Browser::new(fx);
    browser.sign_in(fx, account).await;
    (browser, home, cabin)
}

#[tokio::test]
async fn authorize_asks_every_mcp_extension_for_each_eligible_household() {
    let fx = Fixture::new().await;
    let (browser, home, cabin) = member_of_two(&fx).await;
    // The first extension already says yes; the second must still be asked.
    let first = Answering::new(Some(true));
    let second = Answering::new(Some(false));
    fx.consent.set(vec![first.clone(), second.clone()]);

    let page = browser
        .authorize(&mcp_params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;

    assert_eq!(page.status, StatusCode::OK, "{:?}", page.location);
    for extension in [&first, &second] {
        let mut asked = extension.households();
        asked.sort_by_key(stube_sdk::Id::uuid);
        let mut expected = [home, cabin];
        expected.sort_by_key(stube_sdk::Id::uuid);
        assert_eq!(asked, expected);
        assert!(
            extension
                .asked
                .lock()
                .unwrap()
                .iter()
                .all(|ask| ask.1 == TOOL)
        );
    }
    // One extension needs consent, so nothing renews an earlier approval.
    assert!(!page.body.contains("approved this agent here before"));
}

#[tokio::test]
async fn current_approval_still_shows_the_page_and_says_it_renews() {
    let fx = Fixture::new().await;
    let (browser, _) = signed_in_member(&fx).await;
    let only = Answering::new(Some(false));
    fx.consent.set(vec![only.clone()]);
    let request = mcp_params(TOOL, TOOL_REDIRECT, "files:read");

    let page = browser.authorize(&request).await;

    // No extension needs consent, and consent is still explicit.
    assert_eq!(page.status, StatusCode::OK, "{:?}", page.location);
    assert!(page.body.contains("approved this agent here before"));
    assert!(page.param("code").is_none());
    assert_eq!(only.households().len(), 1);
    let mut silent = request.clone();
    silent.push(("prompt", "none"));
    let answer = browser.authorize(&silent).await;
    assert_eq!(answer.param("error").as_deref(), Some("consent_required"));
    assert_eq!(only.households().len(), 2);
}

#[tokio::test]
async fn failing_mcp_extension_counts_as_needing_consent() {
    let fx = Fixture::new().await;
    let (browser, _) = signed_in_member(&fx).await;
    let broken = Answering::new(None);
    let fine = Answering::new(Some(false));
    fx.consent.set(vec![broken.clone(), fine.clone()]);

    let page = browser
        .authorize(&mcp_params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;

    assert_eq!(page.status, StatusCode::OK, "{:?}", page.location);
    assert!(!page.body.contains("approved this agent here before"));
    assert_eq!(fine.households().len(), 1);
}

#[tokio::test]
async fn first_party_mcp_request_asks_the_extensions_too() {
    let fx = Fixture::new().await;
    web_client(&fx).await;
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, "member").await;
    let mut browser = Browser::new(&fx);
    browser.sign_in(&fx, account).await;
    let only = Answering::new(Some(true));
    fx.consent.set(vec![only.clone()]);

    let page = browser
        .authorize(&mcp_params(
            APP_CLIENT_ID,
            APP_PRIVATE_USE_REDIRECT,
            "files:read",
        ))
        .await;

    assert_eq!(page.status, StatusCode::OK, "{:?}", page.location);
    assert_eq!(only.households(), [household]);
    assert_eq!(only.asked.lock().unwrap()[0].1, APP_CLIENT_ID);
}

#[tokio::test]
async fn api_authorize_never_asks_the_mcp_extensions() {
    let fx = Fixture::new().await;
    let (browser, _) = signed_in_member(&fx).await;
    let only = Answering::new(Some(true));
    fx.consent.set(vec![only.clone()]);

    let page = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;
    browser.decide(&page, "allow", None).await;
    // Within the grant, the fast path answers without a page.
    let again = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;

    assert!(again.param("code").is_some(), "{:?}", again.location);
    assert_eq!(only.households().len(), 0);
}
