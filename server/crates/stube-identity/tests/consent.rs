//! The consent page of third-party clients and the grants it records.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use http::StatusCode;
use stube_identity::authn::totp::TotpSecret;
use stube_identity::clock::Clock;
use stube_sdk::{AccountId, HouseholdId};

use common::Fixture;
use common::consent::{
    Answering, CHOICE, CHOICE_LABEL, READ_TITLE, READ_TOOL, Spy, WRITE_TITLE, WRITE_TOOL, approvals,
};
use common::oauth::{
    Answer, Browser, ISSUER, TOOL, TOOL_REDIRECT, app_client, codes, dynamic_client, insert_client,
    params, web_client,
};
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
    assert!(page.body.contains("<li>See and change your files</li>"));
    assert!(!page.body.contains("<li>See your files</li>"));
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
async fn page_says_what_each_area_allows_and_whom_it_acts_for() {
    let fx = Fixture::new().await;
    let (browser, _) = signed_in_member(&fx).await;
    let said = async |scope: &str| {
        let page = browser.authorize(&params(TOOL, TOOL_REDIRECT, scope)).await;
        assert_eq!(page.status, StatusCode::OK, "{:?}", page.location);
        assert!(
            page.body.contains(
                "wants access as <strong>alice</strong> (alice) in <strong>Home</strong>"
            ),
            "{}",
            page.body
        );
        page.body
            .lines()
            .filter_map(|line| line.trim().strip_prefix("<li>"))
            .filter_map(|line| line.strip_suffix("</li>"))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let core = "your account and household, such as members, activity and sharing";
    assert_eq!(
        said("core:read files:read").await,
        [format!("See {core}"), "See your files".to_owned()]
    );
    // A write scope also reads, so it never says only "change".
    assert_eq!(
        said("core:write files:write").await,
        [
            format!("See and change {core}"),
            "See and change your files".to_owned()
        ]
    );
    // One line per area, the stronger one, where the area is first asked for.
    assert_eq!(
        said("files:read core:read files:write").await,
        [
            "See and change your files".to_owned(),
            format!("See {core}")
        ]
    );
}

#[tokio::test]
async fn page_groups_what_the_app_may_do_and_keeps_refusing_beside_allowing() {
    let fx = Fixture::new().await;
    let (browser, _) = signed_in_member(&fx).await;
    let page = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "openid core:read files:write"))
        .await;
    assert_eq!(page.status, StatusCode::OK, "{:?}", page.location);

    let at = |needle: &str| {
        page.body
            .find(needle)
            .unwrap_or_else(|| panic!("{needle}: {}", page.body))
    };
    // A write scope also deletes, so its group says so.
    let order = [
        at("Can view, change and delete</h2>"),
        at("<li>See and change your files</li>"),
        at("Can view only</h2>"),
        at("<li>See your account and household"),
        at("Your sign-in</h2>"),
        at("<li>Confirm who you are</li>"),
    ];
    assert!(order.is_sorted(), "{order:?}: {}", page.body);
    // The two answers are next to each other.
    let between = &page.body[at(r#"value="allow""#)..at(r#"value="deny""#)];
    assert_eq!(between.matches("<button").count(), 1, "{between}");
    assert!(page.body.contains(r#"<p class="intro">"#), "{}", page.body);
}

#[tokio::test]
async fn page_for_two_households_says_the_choice_decides() {
    let fx = Fixture::new().await;
    let (browser, _, _) = member_of_two(&fx).await;
    let page = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;
    assert!(
        page.body
            .contains("(alice) in the household you choose below"),
        "{}",
        page.body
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
    assert!(page.body.contains(READ_TITLE), "{}", page.body);
    assert!(page.body.contains(WRITE_TITLE), "{}", page.body);
    assert!(page.body.contains("can see, change and delete"));
    assert!(page.body.contains(
        "<li>It asks you before it uses a tool that can delete or overwrite. If the app cannot ask, Stube refuses.</li>"
    ));
    assert!(
        page.body
            .contains("Let it delete or overwrite without asking me")
    );
    assert!(page.body.contains(CHOICE_LABEL));
    assert_eq!(spy.granted_calls(), 0);
    assert_eq!(approvals(&fx).await.len(), 0);
    assert_eq!(grants(&fx).await.len(), 0);

    let field = format!("choice.{household}.{CHOICE}");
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
            false
        )]
    );
    assert_eq!(spy.granted_calls(), 1);
    assert_eq!(spy.choices.lock().unwrap().get(CHOICE), Some(&true));
    assert_eq!(codes(&fx).await[0].household, Some(household.uuid()));
}

#[tokio::test]
async fn unchecked_choice_is_off_and_forged_choices_are_ignored() {
    let fx = Fixture::new().await;
    let spy = Spy::attach(&fx).await;
    let (browser, _) = signed_in_member(&fx).await;
    let page = browser
        .authorize(&mcp_params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;

    // A choice of another household and an unknown choice name change nothing.
    let other = format!("choice.{}.{CHOICE}", HouseholdId::new());
    let answer = browser
        .decide_with(
            &page,
            "allow",
            None,
            &[(other.as_str(), "on"), (CHOICE, "on")],
        )
        .await;

    assert!(answer.param("code").is_some());
    assert_eq!(
        *spy.choices.lock().unwrap(),
        [(CHOICE.to_owned(), false)].into_iter().collect()
    );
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
    assert!(page.body.contains(READ_TITLE));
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
    assert!(page.body.contains(READ_TITLE));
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
    assert!(!page.body.contains(READ_TITLE));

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
    let spy = Spy::attach(&fx).await;
    let (browser, _) = signed_in_member(&fx).await;
    let request = mcp_params(TOOL, TOOL_REDIRECT, "files:read");
    let first = browser.authorize(&request).await;
    assert!(!first.body.contains("approved this agent here before"));
    browser.decide(&first, "allow", None).await;
    assert_eq!(spy.granted_calls(), 1);

    // The approval is current and covers the scopes: consent is still explicit.
    let page = browser.authorize(&request).await;
    assert_eq!(page.status, StatusCode::OK, "{:?}", page.location);
    assert!(page.body.contains("approved this agent here before"));
    assert!(page.param("code").is_none());
    let mut silent = request.clone();
    silent.push(("prompt", "none"));
    let answer = browser.authorize(&silent).await;
    assert_eq!(answer.param("error").as_deref(), Some("consent_required"));

    // Scopes beyond the earlier grant are new consent, not a renewal.
    let wider = browser
        .authorize(&mcp_params(TOOL, TOOL_REDIRECT, "files:read files:write"))
        .await;
    assert_eq!(wider.status, StatusCode::OK);
    assert!(!wider.body.contains("approved this agent here before"));
}

#[tokio::test]
async fn no_renewal_is_claimed_without_an_extension() {
    let fx = Fixture::new().await;
    let (browser, _) = signed_in_member(&fx).await;
    let request = mcp_params(TOOL, TOOL_REDIRECT, "files:read");
    let page = browser.authorize(&request).await;
    browser.decide(&page, "allow", None).await;

    // An `/mcp` grant exists, but no extension applies: nothing is being renewed.
    let again = browser.authorize(&request).await;

    assert_eq!(again.status, StatusCode::OK);
    assert!(!again.body.contains("approved this agent here before"));
}

#[tokio::test]
async fn no_renewal_is_claimed_when_the_person_never_gave_an_mcp_grant() {
    let fx = Fixture::new().await;
    fx.consent.set(vec![Answering::new(Some(false))]);
    let (browser, _) = signed_in_member(&fx).await;

    // An extension that needs nothing is not a grant the person gave.
    let page = browser
        .authorize(&mcp_params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;

    assert_eq!(page.status, StatusCode::OK);
    assert!(!page.body.contains("approved this agent here before"));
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

#[tokio::test]
async fn mcp_approval_does_not_silently_authorize_api() {
    let fx = Fixture::new().await;
    Spy::attach(&fx).await;
    let (browser, _) = signed_in_member(&fx).await;
    let page = browser
        .authorize(&mcp_params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;
    assert!(
        browser
            .decide(&page, "allow", None)
            .await
            .param("code")
            .is_some()
    );

    // The person agreed to the agent's tools, not to `/api` access for the same client.
    let api = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;

    assert_eq!(api.status, StatusCode::OK, "{:?}", api.location);
    assert!(api.param("code").is_none());
}

/// The stored grants as `(client, resource, scopes)`, oldest first.
async fn stored(fx: &Fixture) -> Vec<(String, String, Vec<String>)> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let rows = sqlx::query_as(
        "SELECT client_id, resource, scopes FROM core.consent_grants ORDER BY resource, client_id",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

#[tokio::test]
async fn api_grant_does_not_authorize_mcp() {
    let fx = Fixture::new().await;
    Spy::attach(&fx).await;
    let (browser, _) = signed_in_member(&fx).await;
    let page = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;
    browser.decide(&page, "allow", None).await;

    let mcp = browser
        .authorize(&mcp_params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;

    assert_eq!(mcp.status, StatusCode::OK, "{:?}", mcp.location);
    assert!(mcp.param("code").is_none());
    assert_eq!(
        stored(&fx).await,
        [(
            TOOL.to_owned(),
            "api".to_owned(),
            vec!["files:read".to_owned()]
        )]
    );
}

#[tokio::test]
async fn api_and_mcp_grants_coexist_and_each_covers_only_its_resource() {
    let fx = Fixture::new().await;
    Spy::attach(&fx).await;
    let (browser, _) = signed_in_member(&fx).await;
    let api = params(TOOL, TOOL_REDIRECT, "files:read");
    let mcp = mcp_params(TOOL, TOOL_REDIRECT, "files:read files:write");
    let page = browser.authorize(&mcp).await;
    browser.decide(&page, "allow", None).await;
    let page = browser.authorize(&api).await;
    assert_eq!(
        page.status,
        StatusCode::OK,
        "the /mcp grant must not cover /api"
    );
    browser.decide(&page, "allow", None).await;

    // Two independent rows, each with the scopes agreed for its resource.
    assert_eq!(
        stored(&fx).await,
        [
            (
                TOOL.to_owned(),
                "api".to_owned(),
                vec!["files:read".to_owned()]
            ),
            (
                TOOL.to_owned(),
                "mcp".to_owned(),
                vec!["files:read".to_owned(), "files:write".to_owned()]
            ),
        ]
    );
    // `/api` is covered for what was agreed there, and only that.
    let covered = browser.authorize(&api).await;
    assert!(covered.param("code").is_some(), "{:?}", covered.location);
    let wider = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "files:read files:write"))
        .await;
    assert_eq!(
        wider.status,
        StatusCode::OK,
        "files:write was agreed for /mcp only"
    );
}

#[tokio::test]
async fn legacy_grant_authorizes_neither_resource_and_is_kept() {
    let fx = Fixture::new().await;
    Spy::attach(&fx).await;
    let (browser, household) = signed_in_member(&fx).await;
    {
        let mut tx = fx.db().instance_tx().await.unwrap();
        let account: AccountId =
            sqlx::query_scalar("SELECT id FROM core.accounts WHERE username = 'alice'")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        // A grant from before the audience was recorded, as the migration keeps it.
        sqlx::query(
            "INSERT INTO core.consent_grants (account_id, client_id, household_id, resource, \
               scopes, updated_at) VALUES ($1, $2, $3, 'legacy', '{files:read}', now())",
        )
        .bind(account)
        .bind(TOOL)
        .bind(household)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    let api = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;
    let mcp = browser
        .authorize(&mcp_params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;

    // Both ask again; the old row stays, and fresh consent adds a row beside it.
    assert_eq!(api.status, StatusCode::OK, "{:?}", api.location);
    assert_eq!(mcp.status, StatusCode::OK, "{:?}", mcp.location);
    assert!(!mcp.body.contains("approved this agent here before"));
    browser.decide(&api, "allow", None).await;
    assert_eq!(
        stored(&fx).await,
        [
            (
                TOOL.to_owned(),
                "api".to_owned(),
                vec!["files:read".to_owned()]
            ),
            (
                TOOL.to_owned(),
                "legacy".to_owned(),
                vec!["files:read".to_owned()]
            ),
        ]
    );
}

/// The authorization request a redirect to the sign-in page resumes, as its path and query.
fn resumed(answer: &Answer) -> String {
    let location = answer.location.as_deref().unwrap();
    assert!(location.starts_with("/login?next="), "{location}");
    let next = answer.param("next").unwrap();
    assert!(next.starts_with("/oauth/authorize?"), "{next}");
    next
}

const PASSWORD: &str = "correct horse battery";

/// Sets a password and TOTP on `account` and moves the clock to the step after setup.
async fn set_password(fx: &Fixture, account: AccountId) -> TotpSecret {
    let secret = TotpSecret::generate().unwrap();
    let code = secret.code_at(fx.clock.now_unix());
    fx.passwords()
        .set(account, PASSWORD, &secret, &code)
        .await
        .unwrap();
    fx.clock.advance_secs(30);
    secret
}

/// `alice` with a password and TOTP and no household.
async fn account_with_password(fx: &Fixture) -> (AccountId, TotpSecret) {
    let account = fx.account("alice").await;
    let secret = set_password(fx, account).await;
    (account, secret)
}

/// `alice` in "Home", with a password and TOTP; the clock has moved to the step after setup.
async fn member_with_password(fx: &Fixture) -> (AccountId, TotpSecret) {
    dynamic_client(fx).await;
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, "member").await;
    let secret = set_password(fx, account).await;
    (account, secret)
}

/// Signs `account` in and approves `TOOL` for `files:read`, leaving a saved grant.
async fn save_grant(fx: &Fixture, account: AccountId) {
    let request = params(TOOL, TOOL_REDIRECT, "files:read");
    let mut browser = Browser::new(fx);
    browser.sign_in(fx, account).await;
    let page = browser.authorize(&request).await;
    assert_eq!(page.status, StatusCode::OK);
    let answer = browser.decide(&page, "allow", None).await;
    assert!(answer.param("code").is_some(), "{:?}", answer.location);
    assert_eq!(codes(fx).await.len(), 1);
}

/// A fresh browser signs in with password and TOTP for `request` and returns
/// the browser and what its resumed authorization request answered.
async fn resume_with_password(
    fx: &Fixture,
    request: &[(&str, &str)],
    secret: &TotpSecret,
) -> (Browser, Answer) {
    resume_with_password_after(fx, request, secret, 1).await
}

/// [`resume_with_password`] after the given seconds between opening the request
/// and finishing password and TOTP sign-in.
async fn resume_with_password_after(
    fx: &Fixture,
    request: &[(&str, &str)],
    secret: &TotpSecret,
    wait_secs: i64,
) -> (Browser, Answer) {
    let mut fresh = Browser::new(fx);
    let login = fresh.authorize(request).await;
    let next = resumed(&login);
    fx.clock.advance_secs(wait_secs);
    let code = secret.code_at(fx.clock.now_unix());
    let sign_in = fresh
        .sign_in_with_password(&next, "alice", PASSWORD, &code)
        .await;
    assert_eq!(sign_in.status, StatusCode::SEE_OTHER, "{}", sign_in.body);
    assert_eq!(sign_in.location.as_deref(), Some(next.as_str()));
    let page = fresh.get(&next).await;
    (fresh, page)
}

#[tokio::test]
async fn resumed_sign_in_shows_allow_even_with_saved_grant() {
    let fx = Fixture::new().await;
    let (account, secret) = member_with_password(&fx).await;
    // The same client, server and account already approved `/api`.
    let request = params(TOOL, TOOL_REDIRECT, "files:read");
    save_grant(&fx, account).await;

    // A fresh browser signs in with password and TOTP for the same request.
    let (fresh, page) = resume_with_password(&fx, &request, &secret).await;
    assert_eq!(
        page.status,
        StatusCode::OK,
        "{:?} {}",
        page.location,
        page.body
    );
    assert!(page.body.contains("Allow Tool?"), "{}", page.body);
    assert!(
        page.csp
            .contains("form-action 'self' https://tool.example;"),
        "{}",
        page.csp
    );
    assert_eq!(codes(&fx).await.len(), 1, "no code before Allow");

    let answer = fresh.decide(&page, "allow", None).await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER);
    let location = answer.location.as_deref().unwrap();
    assert!(
        location.starts_with("https://tool.example/cb?"),
        "{location}"
    );
    assert!(answer.param("code").is_some());
    assert_eq!(answer.param("state").as_deref(), Some("xyz"));
    assert_eq!(answer.param("iss").as_deref(), Some(ISSUER));
    assert_eq!(codes(&fx).await.len(), 2);

    // The same signed-in session reuses the saved approval without a page.
    let again = fresh.authorize(&request).await;
    assert_eq!(again.status, StatusCode::SEE_OTHER, "{}", again.body);
    assert!(again.param("code").is_some(), "{:?}", again.location);
    assert_eq!(again.param("state").as_deref(), Some("xyz"));
    assert_eq!(again.param("iss").as_deref(), Some(ISSUER));
    assert_eq!(codes(&fx).await.len(), 3);
}

#[tokio::test]
async fn resumed_sign_in_after_marker_lifetime_still_shows_allow() {
    let fx = Fixture::new().await;
    let (account, secret) = member_with_password(&fx).await;
    let request = params(TOOL, TOOL_REDIRECT, "files:read");
    save_grant(&fx, account).await;

    // The sign-in marker is past its ten-minute lifetime when sign-in finishes.
    let (fresh, page) = resume_with_password_after(&fx, &request, &secret, 11 * 60).await;
    assert_eq!(
        page.status,
        StatusCode::OK,
        "{:?} {}",
        page.location,
        page.body
    );
    assert!(page.body.contains("Allow Tool?"), "{}", page.body);
    assert!(
        page.csp
            .contains("form-action 'self' https://tool.example;"),
        "{}",
        page.csp
    );
    assert_eq!(codes(&fx).await.len(), 1, "no code before Allow");

    let answer = fresh.decide(&page, "allow", None).await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER);
    let location = answer.location.as_deref().unwrap();
    assert!(
        location.starts_with("https://tool.example/cb?"),
        "{location}"
    );
    assert!(answer.param("code").is_some());
    assert_eq!(answer.param("state").as_deref(), Some("xyz"));
    assert_eq!(answer.param("iss").as_deref(), Some(ISSUER));
    assert_eq!(codes(&fx).await.len(), 2);
}

#[tokio::test]
async fn prompt_none_keeps_silent_with_saved_grant_and_marker() {
    let fx = Fixture::new().await;
    let (account, _) = member_with_password(&fx).await;
    save_grant(&fx, account).await;
    let mut browser = Browser::new(&fx);
    browser.sign_in(&fx, account).await;

    let mut request = params(TOOL, TOOL_REDIRECT, "files:read");
    request.push(("prompt", "none"));
    request.push(("stube_login", "expired.unsigned"));
    let answer = browser.authorize(&request).await;

    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    assert!(answer.param("code").is_some(), "{:?}", answer.location);
    assert_eq!(answer.param("state").as_deref(), Some("xyz"));
    assert_eq!(answer.param("iss").as_deref(), Some(ISSUER));
    assert_eq!(codes(&fx).await.len(), 2);
}

#[tokio::test]
async fn resumed_sign_in_deny_redirects_access_denied() {
    let fx = Fixture::new().await;
    let (account, secret) = member_with_password(&fx).await;
    let request = params(TOOL, TOOL_REDIRECT, "files:read");
    save_grant(&fx, account).await;

    let (fresh, page) = resume_with_password(&fx, &request, &secret).await;
    assert_eq!(page.status, StatusCode::OK, "{:?}", page.location);
    assert!(page.body.contains("Allow Tool?"), "{}", page.body);

    let answer = fresh.decide(&page, "deny", None).await;
    let location = answer.location.as_deref().unwrap();
    assert!(
        location.starts_with("https://tool.example/cb?"),
        "{location}"
    );
    assert_eq!(answer.param("error").as_deref(), Some("access_denied"));
    assert_eq!(answer.param("state").as_deref(), Some("xyz"));
    assert_eq!(answer.param("iss").as_deref(), Some(ISSUER));
    assert!(answer.param("code").is_none());
    assert_eq!(codes(&fx).await.len(), 1);
    assert_eq!(grants(&fx).await, [vec!["files:read".to_owned()]]);
}

/// Decodes the HTML entities Askama escapes in an attribute value.
fn decode_html(value: &str) -> String {
    value
        .replace("&#38;", "&")
        .replace("&#34;", "\"")
        .replace("&#39;", "'")
        .replace("&#60;", "<")
        .replace("&#62;", ">")
}

/// The one link on a household refusal page, HTML-decoded.
fn back_link(page: &Answer) -> String {
    let marker = r#"<a class="button primary" href=""#;
    let start = page.body.find(marker).unwrap() + marker.len();
    let end = page.body[start..].find('"').unwrap();
    decode_html(&page.body[start..start + end])
}

/// Checks the 403 page shown when a household refusal comes back from sign-in.
fn assert_household_refusal_page(page: &Answer, redirect: &str, state: &str) {
    assert_eq!(page.status, StatusCode::FORBIDDEN, "{}", page.body);
    assert_eq!(page.location, None, "{:?}", page.location);
    assert_eq!(page.csp, stube_identity::pages::CSP);
    assert_eq!(page.body.matches("<a ").count(), 1, "{}", page.body);
    assert!(
        page.body.contains(">Return to the app</a>"),
        "{}",
        page.body
    );
    let href = back_link(page);
    let (target, query) = href.split_once('?').unwrap();
    assert_eq!(target, redirect);
    let query: std::collections::BTreeMap<String, String> =
        url::form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .collect();
    let value = |name: &str| query.get(name).map(String::as_str);
    assert_eq!(value("error"), Some("access_denied"), "{href}");
    assert_eq!(value("state"), Some(state), "{href}");
    assert_eq!(value("iss"), Some(ISSUER), "{href}");
    assert!(!query.contains_key("code"), "{href}");
}

#[tokio::test]
async fn resumed_sign_in_without_household_links_back_with_access_denied() {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    app_client(&fx).await;
    insert_client(&fx, "loopback-tool", "dynamic", "http://127.0.0.1:5000/cb").await;
    let (_, secret) = account_with_password(&fx).await;

    let https = params(TOOL, TOOL_REDIRECT, "files:read");
    let (_, page) = resume_with_password(&fx, &https, &secret).await;
    assert_household_refusal_page(&page, TOOL_REDIRECT, "xyz");

    let loopback_redirect = "http://127.0.0.1:61234/cb";
    let loopback = params("loopback-tool", loopback_redirect, "files:read");
    let (_, page) = resume_with_password_after(&fx, &loopback, &secret, 30).await;
    assert_household_refusal_page(&page, loopback_redirect, "xyz");

    let app = params(APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, "openid");
    let (_, page) = resume_with_password_after(&fx, &app, &secret, 30).await;
    assert_household_refusal_page(&page, APP_PRIVATE_USE_REDIRECT, "xyz");

    let (_, page) = resume_with_password_after(&fx, &https, &secret, 11 * 60).await;
    assert_household_refusal_page(&page, TOOL_REDIRECT, "xyz");

    assert!(codes(&fx).await.is_empty());
}

#[tokio::test]
async fn household_refusal_link_escapes_state() {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    let (_, secret) = account_with_password(&fx).await;
    let state = "a\"b&c<script>alert(1)</script>";
    let mut request = params(TOOL, TOOL_REDIRECT, "files:read");
    request.retain(|(k, _)| *k != "state");
    request.push(("state", state));

    let (_, page) = resume_with_password(&fx, &request, &secret).await;

    assert_household_refusal_page(&page, TOOL_REDIRECT, state);
    assert!(!page.body.contains(state), "{}", page.body);
    assert!(!page.body.contains("<script>"), "{}", page.body);
}

#[tokio::test]
async fn household_refusal_still_redirects_without_sign_in() {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    let account = fx.account("alice").await;
    let mut browser = Browser::new(&fx);
    browser.sign_in(&fx, account).await;

    let answer = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "files:read"))
        .await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    assert!(
        answer
            .location
            .as_deref()
            .unwrap()
            .starts_with(TOOL_REDIRECT)
    );
    assert_eq!(answer.param("error").as_deref(), Some("access_denied"));
    assert_eq!(answer.param("state").as_deref(), Some("xyz"));
    assert_eq!(answer.param("iss").as_deref(), Some(ISSUER));
    assert!(answer.param("code").is_none());

    let mut silent = params(TOOL, TOOL_REDIRECT, "files:read");
    silent.push(("prompt", "none"));
    silent.push(("stube_login", "forged.unsigned"));
    let answer = browser.authorize(&silent).await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
    assert_eq!(answer.param("error").as_deref(), Some("access_denied"));
    assert_eq!(answer.param("state").as_deref(), Some("xyz"));
    assert_eq!(answer.param("iss").as_deref(), Some(ISSUER));
    assert!(answer.param("code").is_none());
    assert!(codes(&fx).await.is_empty());
}

#[tokio::test]
async fn resumed_sign_in_with_unknown_household_links_back() {
    let fx = Fixture::new().await;
    let (_, secret) = member_with_password(&fx).await;
    let elsewhere = fx.household("Elsewhere").await.to_string();
    let mut request = params(TOOL, TOOL_REDIRECT, "files:read");
    request.push(("household", &elsewhere));

    let (_, page) = resume_with_password(&fx, &request, &secret).await;

    assert_household_refusal_page(&page, TOOL_REDIRECT, "xyz");
    assert!(codes(&fx).await.is_empty());
}

#[tokio::test]
async fn use_another_account_ends_the_session_and_resumes_the_same_request() {
    let fx = Fixture::new().await;
    let (mut browser, household) = signed_in_member(&fx).await;
    let mut request = params(TOOL, TOOL_REDIRECT, "openid files:read");
    request.push(("nonce", "n-1"));
    let page = browser.authorize(&request).await;
    assert!(page.body.contains("Use another account"), "{}", page.body);

    // Nothing the form sends chooses where the sign-in returns to.
    let answer = browser
        .decide_with(&page, "switch", None, &[("next", "https://evil.example/")])
        .await;

    let next = resumed(&answer);
    let (_, query) = next.split_once('?').unwrap();
    let kept: Vec<(String, String)> = url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    for (name, value) in &request {
        let pair = ((*name).to_owned(), (*value).to_owned());
        assert!(kept.contains(&pair), "{name} in {next}");
    }
    assert!(!next.contains("evil"), "{next}");
    let cleared = answer.set_cookie.as_deref().unwrap();
    assert!(cleared.contains("Max-Age=0"), "{cleared}");
    assert_eq!(codes(&fx).await.len(), 0);
    // The session is over, not only the cookie.
    let after = browser.authorize(&request).await;
    assert!(
        after.location.as_deref().unwrap().starts_with("/login?"),
        "{:?}",
        after.location
    );

    let bob = fx.account("bob").await;
    fx.member(household, bob, "member").await;
    browser.sign_in(&fx, bob).await;
    let again = browser.get(&next).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert!(again.body.contains("(bob)"), "{}", again.body);
    let done = browser.decide(&again, "allow", None).await;
    assert_eq!(done.param("state").as_deref(), Some("xyz"));
    assert!(done.param("code").is_some(), "{:?}", done.location);
}

#[tokio::test]
async fn another_session_cannot_switch_the_account() {
    let fx = Fixture::new().await;
    let (browser, _) = signed_in_member(&fx).await;
    let request = params(TOOL, TOOL_REDIRECT, "files:read");
    let page = browser.authorize(&request).await;
    let account = fx.account("mallory").await;
    let mut other = Browser::new(&fx);
    other.sign_in(&fx, account).await;

    let answer = other.decide(&page, "switch", None).await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN);
    assert_eq!(browser.authorize(&request).await.status, StatusCode::OK);
}

/// The "Continue as" page of a first-party client offers it too.
#[tokio::test]
async fn continue_as_page_offers_another_account() {
    let fx = Fixture::new().await;
    let (browser, _, _) = common::oauth::web_member(&fx).await;
    let request = params(
        stube_identity::oauth::clients::WEB_CLIENT_ID,
        "https://home.example/bff/callback",
        "openid",
    );

    let page = browser.authorize(&request).await;

    assert!(page.body.contains("Continue as"), "{}", page.body);
    assert!(page.body.contains("Use another account"), "{}", page.body);
}

async fn set_language(fx: &Fixture, language: &str) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET language = $1")
        .bind(language)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn consent_is_german_for_a_german_account() {
    let fx = Fixture::new().await;
    let (browser, _) = signed_in_member(&fx).await;
    Spy::attach(&fx).await;
    set_language(&fx, "de").await;

    let page = browser
        .authorize(&params(TOOL, TOOL_REDIRECT, "core:read files:write"))
        .await;
    for text in [
        "<html lang=\"de\">",
        "Tool Zugriff erlauben?",
        "(nicht geprüft)",
        "möchte als <strong>alice</strong> (alice) in <strong>Home</strong>",
        "Die Anwendung darf dann:",
        "Darf ansehen, ändern und löschen",
        "<li>files ansehen und ändern</li>",
        "<li>Konto und Haushalt ansehen, etwa Mitglieder, Aktivität und Freigaben</li>",
        "Stube kann nicht prüfen, wer diese Anwendung betreibt.",
        ">Erlauben</button>",
        ">Ablehnen</button>",
    ] {
        assert!(page.body.contains(text), "{text}: {}", page.body);
    }
    assert!(!page.body.contains("It will be able to"), "{}", page.body);

    let mut mcp = params(TOOL, TOOL_REDIRECT, "files:read files:write");
    mcp.push(("resource", "https://home.example/mcp"));
    set_language(&fx, "de-x-formal").await;
    let page = browser.authorize(&mcp).await;
    for text in [
        "Werkzeuge: Files",
        // A tool with a German title is shown with it, one without stays marked English.
        "<strong>Datei lesen</strong>: darf ansehen",
        "<strong lang=\"en\">Delete file</strong>: darf ansehen, ändern und löschen",
        "Änderungen",
        "Sie werden gefragt, bevor",
        "Löschen oder Überschreiben ohne Nachfrage erlauben",
    ] {
        assert!(page.body.contains(text), "{text}: {}", page.body);
    }
}
