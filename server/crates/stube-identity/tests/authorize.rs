//! `/oauth/authorize`: request validation, sign-in, household selection,
//! prompts and the "Continue as" confirmation of first-party clients.

pub mod common;

use http::StatusCode;
use stube_identity::clock::Clock;
use stube_identity::oauth::clients::{
    APP_CLAIMED_REDIRECT, APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT,
};

use common::Fixture;
use common::oauth::{
    Browser, ISSUER, TOOL, TOOL_REDIRECT, WEB, WEB_REDIRECT, app_client, codes, dynamic_client,
    make_instance_admin, member, params, web_client,
};

#[tokio::test]
async fn plain_pkce_is_invalid_request() {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    let (browser, _, _) = member(&fx, "member").await;

    for (name, value) in [
        ("code_challenge_method", "plain"),
        ("code_challenge_method", ""),
    ] {
        let mut request = params(TOOL, TOOL_REDIRECT, "openid");
        request.retain(|(k, _)| *k != name);
        request.push((name, value));
        let answer = browser.authorize(&request).await;
        assert_eq!(answer.status, StatusCode::SEE_OTHER, "{value:?}");
        assert!(
            answer
                .location
                .as_deref()
                .unwrap()
                .starts_with(TOOL_REDIRECT)
        );
        assert_eq!(answer.param("error").as_deref(), Some("invalid_request"));
        assert_eq!(answer.param("state").as_deref(), Some("xyz"));
        assert_eq!(answer.param("iss").as_deref(), Some(ISSUER));
    }
    // An oversized state is never echoed, whatever else is wrong.
    let long_state = "s".repeat(2000);
    let mut long = params(TOOL, TOOL_REDIRECT, "openid");
    long.retain(|(k, _)| *k != "state" && *k != "response_type");
    long.push(("state", &long_state));
    let answer = browser.authorize(&long).await;
    assert_eq!(answer.param("error").as_deref(), Some("invalid_request"));
    assert_eq!(answer.param("state"), None);

    let mut missing = params(TOOL, TOOL_REDIRECT, "openid");
    missing.retain(|(k, _)| *k != "code_challenge");
    let answer = browser.authorize(&missing).await;
    assert_eq!(answer.param("error").as_deref(), Some("invalid_request"));

    let mut token = params(TOOL, TOOL_REDIRECT, "openid");
    token.retain(|(k, _)| *k != "response_type");
    token.push(("response_type", "token"));
    let answer = browser.authorize(&token).await;
    assert_eq!(
        answer.param("error").as_deref(),
        Some("unsupported_response_type")
    );
    assert_eq!(codes(&fx).await.len(), 0);
}

#[tokio::test]
async fn unknown_client_renders_error_page() {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    app_client(&fx).await;
    let (browser, _, _) = member(&fx, "member").await;

    for request in [
        params("nobody", TOOL_REDIRECT, "openid"),
        params(TOOL, "https://evil.example/cb", "openid"),
        params(TOOL, "https://tool.example/cb/", "openid"),
        // `stube-app` registered no loopback redirect.
        params(APP_CLIENT_ID, "http://127.0.0.1:5000/callback", "openid"),
        // An unresolvable document client.
        params("https://tool.example/client.json", TOOL_REDIRECT, "openid"),
    ] {
        let answer = browser.authorize(&request).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{request:?}");
        assert_eq!(answer.location, None);
        assert!(answer.body.contains("Authorization failed"));
    }
    let mut twice = params(TOOL, TOOL_REDIRECT, "openid");
    twice.push(("redirect_uri", TOOL_REDIRECT));
    assert_eq!(
        browser.authorize(&twice).await.status,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn unknown_resource_is_invalid_target() {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    let (browser, _, _) = member(&fx, "member").await;

    let mut request = params(TOOL, TOOL_REDIRECT, "openid");
    request.push(("resource", "https://other.example/"));
    let answer = browser.authorize(&request).await;
    assert_eq!(answer.param("error").as_deref(), Some("invalid_target"));

    // Both resources of this instance are accepted.
    for resource in ["https://home.example/api", "https://home.example/mcp"] {
        let mut request = params(TOOL, TOOL_REDIRECT, "openid");
        request.push(("resource", resource));
        let answer = browser.authorize(&request).await;
        assert_eq!(answer.status, StatusCode::OK, "{resource}");
    }
}

#[tokio::test]
async fn non_member_household_is_access_denied() {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    let (browser, _, _) = member(&fx, "member").await;
    let other = fx.household("Elsewhere").await;

    let other = other.to_string();
    let mut request = params(TOOL, TOOL_REDIRECT, "openid");
    request.push(("household", &other));
    let answer = browser.authorize(&request).await;
    assert_eq!(answer.param("error").as_deref(), Some("access_denied"));
    assert_eq!(answer.param("state").as_deref(), Some("xyz"));

    let mut request = params(TOOL, TOOL_REDIRECT, "openid");
    request.push(("household", "not-an-id"));
    let answer = browser.authorize(&request).await;
    assert_eq!(answer.param("error").as_deref(), Some("invalid_request"));
}

#[tokio::test]
async fn member_of_two_households_chooses_one() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (browser, _, account) = member(&fx, "member").await;
    let cabin = fx.household("Cabin").await;
    fx.member(cabin, account, "member").await;

    let page = browser
        .authorize(&params(APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, "openid"))
        .await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains("Cabin") && page.body.contains("Home"));
    let answer = browser
        .decide(&page, "allow", Some(&cabin.to_string()))
        .await;
    assert!(answer.param("code").is_some());
    assert_eq!(codes(&fx).await[0].household, Some(cabin.uuid()));
}

#[tokio::test]
async fn instance_admin_token_has_no_hh() {
    let fx = Fixture::new().await;
    web_client(&fx).await;
    let household = fx.household("Home").await;
    let account = fx.account("root").await;
    fx.member(household, account, "owner").await;
    let mut browser = Browser::new(&fx);
    browser.sign_in(&fx, account).await;
    let request = params(WEB, WEB_REDIRECT, "openid instance:admin");

    // Not an instance admin: refused.
    let answer = browser.authorize(&request).await;
    assert_eq!(answer.param("error").as_deref(), Some("access_denied"));

    make_instance_admin(&fx, account).await;
    let page = browser.authorize(&request).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains("instance:admin"));
    let answer = browser.decide(&page, "allow", None).await;
    assert!(answer.location.unwrap().starts_with(WEB_REDIRECT));
    let codes = codes(&fx).await;
    assert_eq!(codes.len(), 1);
    assert_eq!(codes[0].household, None);
    assert_eq!(codes[0].scopes, ["openid", "instance:admin"]);

    // Never with household scopes or a household.
    let answer = browser
        .authorize(&params(WEB, WEB_REDIRECT, "instance:admin core:read"))
        .await;
    assert_eq!(answer.param("error").as_deref(), Some("invalid_scope"));
    let household = household.to_string();
    let mut bound = params(WEB, WEB_REDIRECT, "instance:admin");
    bound.push(("household", &household));
    let answer = browser.authorize(&bound).await;
    assert_eq!(answer.param("error").as_deref(), Some("invalid_request"));
}

#[tokio::test]
async fn first_party_prompt_none_is_interaction_required() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (browser, _, _) = member(&fx, "member").await;

    let mut request = params(APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, "openid");
    request.push(("prompt", "none"));
    let answer = browser.authorize(&request).await;
    assert!(
        answer
            .location
            .as_deref()
            .unwrap()
            .starts_with(APP_PRIVATE_USE_REDIRECT)
    );
    assert_eq!(
        answer.param("error").as_deref(),
        Some("interaction_required")
    );

    // Without a session, prompt=none is login_required.
    let anonymous = Browser::new(&fx);
    let answer = anonymous.authorize(&request).await;
    assert_eq!(answer.param("error").as_deref(), Some("login_required"));

    // Without prompt=none, the "Continue as" page names the person and no
    // scope list, and the code waits for the confirmation.
    request.pop();
    let page = browser.authorize(&request).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains("Continue as alice"));
    assert!(!page.body.contains("It will be able to"));
    assert_eq!(codes(&fx).await.len(), 0);
    let answer = browser.decide(&page, "allow", None).await;
    assert!(answer.param("code").is_some());
    assert_eq!(answer.param("iss").as_deref(), Some(ISSUER));
    assert_eq!(codes(&fx).await.len(), 1);
}

#[tokio::test]
async fn max_age_zero_forces_reauth_and_new_auth_time() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (mut browser, _, account) = member(&fx, "member").await;
    let first_sign_in = fx.clock.now();
    fx.clock.advance_secs(3600);

    let mut request = params(APP_CLIENT_ID, APP_CLAIMED_REDIRECT, "openid");
    request.push(("max_age", "0"));
    let answer = browser.authorize(&request).await;
    let login = answer.location.clone().unwrap();
    assert!(login.starts_with("/login?next="), "{login}");
    let next = answer.param("next").unwrap();
    assert!(next.starts_with("/oauth/authorize?"));

    // The old session does not satisfy the resumed request either.
    assert!(
        browser
            .get(&next)
            .await
            .location
            .unwrap()
            .starts_with("/login?")
    );

    // A tampered marker is ignored.
    let tampered = next.replace("stube_login=", "stube_login=1");
    fx.clock.advance_secs(5);
    browser.sign_in(&fx, account).await;
    fx.clock.advance_secs(1);
    assert!(
        browser
            .get(&tampered)
            .await
            .location
            .unwrap()
            .starts_with("/login?")
    );

    // After signing in again, the resumed request reaches the page.
    fx.clock.advance_secs(5);
    let page = browser.get(&next).await;
    assert_eq!(page.status, StatusCode::OK, "{:?}", page.location);
    let answer = browser.decide(&page, "allow", None).await;
    assert!(answer.param("code").is_some());
    let code = &codes(&fx).await[0];
    assert!(code.auth_time > first_sign_in + time::Duration::hours(1));

    // The login page carries `next` on to the password form.
    let login_page = browser.get(&login).await;
    assert!(login_page.body.contains("name=\"next\""));
}

#[tokio::test]
async fn member_core_admin_is_omitted() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (browser, _, _) = member(&fx, "member").await;

    let page = browser
        .authorize(&params(
            APP_CLIENT_ID,
            APP_PRIVATE_USE_REDIRECT,
            "openid core:admin",
        ))
        .await;
    assert!(!page.body.contains("core:admin"));
    browser.decide(&page, "allow", None).await;
    assert_eq!(codes(&fx).await[0].scopes, ["openid"]);
}

#[tokio::test]
async fn dcr_client_cannot_get_instance_admin() {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    // Even on the instance's own origin, a dynamic client is not first-party.
    let own = "https://home.example/tool/cb";
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.oauth_clients SET redirect_uris = ARRAY[$2] WHERE id = $1")
        .bind(TOOL)
        .bind(own)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (browser, _, account) = member(&fx, "owner").await;
    make_instance_admin(&fx, account).await;

    let answer = browser
        .authorize(&params(TOOL, own, "openid instance:admin"))
        .await;
    assert_eq!(answer.param("error").as_deref(), Some("invalid_scope"));
    assert_eq!(codes(&fx).await.len(), 0);
}

#[tokio::test]
async fn stube_app_instance_admin_is_invalid_scope_on_the_bare_redirects() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (browser, _, account) = member(&fx, "owner").await;
    make_instance_admin(&fx, account).await;
    // On the app-link host itself the claimed redirect is same-origin; the
    // `stube-app` exclusion alone must refuse it.
    let mut app_link_host = Browser::at(&fx, "https://stube.58lab.org");
    app_link_host.cookie.clone_from(&browser.cookie);

    for (browser, redirect) in [
        (&browser, APP_PRIVATE_USE_REDIRECT),
        (&browser, APP_CLAIMED_REDIRECT),
        (&app_link_host, APP_CLAIMED_REDIRECT),
    ] {
        let answer = browser
            .authorize(&params(APP_CLIENT_ID, redirect, "openid instance:admin"))
            .await;
        assert!(answer.location.as_deref().unwrap().starts_with(redirect));
        assert_eq!(
            answer.param("error").as_deref(),
            Some("invalid_scope"),
            "{redirect}"
        );
        assert!(!answer.body.contains("Continue as"));
    }
    assert_eq!(codes(&fx).await.len(), 0);
}

#[tokio::test]
async fn continue_as_names_core_admin_before_issuing() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (browser, _, _) = member(&fx, "owner").await;

    let page = browser
        .authorize(&params(
            APP_CLIENT_ID,
            APP_CLAIMED_REDIRECT,
            "openid core:admin",
        ))
        .await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains("Continue as alice"));
    assert!(
        page.body
            .contains("household administration rights (core:admin)")
    );
    assert!(
        codes(&fx).await.is_empty(),
        "nothing is issued before the confirmation"
    );

    let answer = browser.decide(&page, "allow", None).await;
    assert!(answer.param("code").is_some());
    assert_eq!(codes(&fx).await[0].scopes, ["openid", "core:admin"]);
}

#[tokio::test]
async fn cancelled_admin_confirmation_is_access_denied() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (browser, _, _) = member(&fx, "admin").await;

    let page = browser
        .authorize(&params(
            APP_CLIENT_ID,
            APP_CLAIMED_REDIRECT,
            "openid core:admin",
        ))
        .await;
    assert!(page.body.contains("core:admin"));
    let answer = browser.decide(&page, "deny", None).await;
    assert!(
        answer
            .location
            .as_deref()
            .unwrap()
            .starts_with(APP_CLAIMED_REDIRECT)
    );
    assert_eq!(answer.param("error").as_deref(), Some("access_denied"));
    assert_eq!(answer.param("state").as_deref(), Some("xyz"));
    assert_eq!(codes(&fx).await.len(), 0);

    // The answered request is gone: a second answer finds nothing.
    let again = browser.decide(&page, "allow", None).await;
    assert_eq!(again.status, StatusCode::BAD_REQUEST);
    assert_eq!(codes(&fx).await.len(), 0);
}

#[tokio::test]
async fn redirect_with_response_params_is_refused() {
    let fx = Fixture::new().await;
    dynamic_client(&fx).await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.oauth_clients SET redirect_uris = ARRAY['https://tool.example/cb?iss=x'] \
         WHERE id = $1",
    )
    .bind(TOOL)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (browser, _, _) = member(&fx, "member").await;

    let answer = browser
        .authorize(&params(TOOL, "https://tool.example/cb?iss=x", "openid"))
        .await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(answer.location, None);
}

#[tokio::test]
async fn answer_after_max_age_signs_in_again() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (browser, _, _) = member(&fx, "member").await;

    let mut request = params(APP_CLIENT_ID, APP_CLAIMED_REDIRECT, "openid");
    request.push(("max_age", "120"));
    let page = browser.authorize(&request).await;
    assert_eq!(page.status, StatusCode::OK);
    fx.clock.advance_secs(200);
    let answer = browser.decide(&page, "allow", None).await;
    assert!(
        answer
            .location
            .as_deref()
            .unwrap()
            .starts_with("/oauth/authorize?"),
        "{:?}",
        answer.location
    );
    assert_eq!(codes(&fx).await.len(), 0);
    // The restarted request sends the person to sign in.
    let again = browser.get(answer.location.as_deref().unwrap()).await;
    assert!(again.location.unwrap().starts_with("/login?next="));
}

#[tokio::test]
async fn posted_household_must_still_be_a_membership() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (browser, home, account) = member(&fx, "member").await;
    let cabin = fx.household("Cabin").await;
    fx.member(cabin, account, "member").await;

    let page = browser
        .authorize(&params(APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, "openid"))
        .await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id = $1")
        .bind(cabin)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let answer = browser
        .decide(&page, "allow", Some(&cabin.to_string()))
        .await;
    assert_eq!(answer.param("error").as_deref(), Some("access_denied"));
    assert_eq!(codes(&fx).await.len(), 0);
    let _ = home;
}

#[tokio::test]
async fn role_gained_after_the_page_shows_it_again() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (browser, household, account) = member(&fx, "member").await;

    let page = browser
        .authorize(&params(
            APP_CLIENT_ID,
            APP_CLAIMED_REDIRECT,
            "openid core:admin",
        ))
        .await;
    assert!(!page.body.contains("core:admin"));
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.memberships SET role = 'owner' WHERE household_id = $1 AND account_id = $2",
    )
    .bind(household)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let answer = browser.decide(&page, "allow", None).await;
    assert!(
        answer
            .location
            .as_deref()
            .unwrap()
            .starts_with("/oauth/authorize?")
    );
    assert_eq!(codes(&fx).await.len(), 0);
    let again = browser.get(answer.location.as_deref().unwrap()).await;
    assert!(again.body.contains("core:admin"));
}

#[tokio::test]
async fn sign_in_earlier_in_the_same_second_does_not_resume() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (mut browser, _, account) = member(&fx, "member").await;
    fx.clock.advance(time::Duration::milliseconds(100));
    browser.sign_in(&fx, account).await;

    // The request is sent to sign in 700 ms later, in the same second.
    fx.clock.advance(time::Duration::milliseconds(700));
    let mut request = params(APP_CLIENT_ID, APP_CLAIMED_REDIRECT, "openid");
    request.push(("prompt", "login"));
    let answer = browser.authorize(&request).await;
    let next = answer.param("next").unwrap();
    assert!(
        browser
            .get(&next)
            .await
            .location
            .unwrap()
            .starts_with("/login?")
    );

    // A sign-in 100 ms after the marker, still in that second, resumes it.
    fx.clock.advance(time::Duration::milliseconds(100));
    browser.sign_in(&fx, account).await;
    assert_eq!(browser.get(&next).await.status, StatusCode::OK);
}

#[tokio::test]
async fn earlier_session_gets_no_interaction_floor() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (browser, _, _) = member(&fx, "member").await;
    fx.clock.advance_secs(25);

    // A 25-second-old session meets max_age=30 and sees the page …
    let mut request = params(APP_CLIENT_ID, APP_CLAIMED_REDIRECT, "openid");
    request.push(("max_age", "30"));
    let page = browser.authorize(&request).await;
    assert_eq!(page.status, StatusCode::OK);
    // … but answering at 45 seconds is too late: sign in again.
    fx.clock.advance_secs(20);
    let answer = browser.decide(&page, "allow", None).await;
    assert!(
        answer
            .location
            .as_deref()
            .unwrap()
            .starts_with("/oauth/authorize?")
    );
    assert_eq!(codes(&fx).await.len(), 0);
}

#[tokio::test]
async fn role_gained_in_the_chosen_household_shows_the_page_again() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (browser, _, account) = member(&fx, "owner").await;
    let cabin = fx.household("Cabin").await;
    fx.member(cabin, account, "member").await;

    // `core:admin` is named for Home; Cabin would not get it.
    let page = browser
        .authorize(&params(
            APP_CLIENT_ID,
            APP_CLAIMED_REDIRECT,
            "openid core:admin",
        ))
        .await;
    assert!(page.body.contains("core:admin"));
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role = 'admin' WHERE household_id = $1")
        .bind(cabin)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let answer = browser
        .decide(&page, "allow", Some(&cabin.to_string()))
        .await;
    assert!(
        answer
            .location
            .as_deref()
            .unwrap()
            .starts_with("/oauth/authorize?")
    );
    assert_eq!(codes(&fx).await.len(), 0);
}

#[tokio::test]
async fn single_household_swapped_after_the_page_is_access_denied() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (browser, home, account) = member(&fx, "member").await;

    let page = browser
        .authorize(&params(APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, "openid"))
        .await;
    let shown = page.field("household");
    assert_eq!(shown, home.to_string());
    // Home is gone and Cabin is now the only household.
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id = $1")
        .bind(home)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let cabin = fx.household("Cabin").await;
    fx.member(cabin, account, "member").await;

    let answer = browser.decide(&page, "allow", Some(&shown)).await;
    assert_eq!(answer.param("error").as_deref(), Some("access_denied"));
    assert_eq!(codes(&fx).await.len(), 0);
}

#[tokio::test]
async fn continue_as_is_german_for_a_german_browser() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (mut browser, _, _) = member(&fx, "member").await;
    browser.languages = Some("de-DE, en;q=0.5");

    let request = params(APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, "openid");
    let page = browser.authorize(&request).await;
    assert!(page.body.contains("<html lang=\"de\">"), "{}", page.body);
    assert!(page.body.contains("Weiter als alice"), "{}", page.body);
    assert!(page.body.contains("</strong> an.</p>"), "{}", page.body);
    assert!(page.body.contains(">Abbrechen<"), "{}", page.body);
    let answer = browser.decide(&page, "allow", None).await;
    assert!(answer.param("code").is_some());
}

#[tokio::test]
async fn account_choice_beats_the_browser() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (mut browser, _, account) = member(&fx, "member").await;
    let request = params(APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, "openid");

    for (choice, browser_asks, expected) in [
        ("de", "en-US", "Weiter als alice"),
        ("en", "de-DE", "Continue as alice"),
        // From a newer server: the browser decides.
        ("fr", "de-DE", "Weiter als alice"),
        ("de-x-formal", "en-US", "Weiter als alice"),
    ] {
        let mut tx = fx.db().instance_tx().await.unwrap();
        sqlx::query("UPDATE core.accounts SET language = $2 WHERE id = $1")
            .bind(account)
            .bind(choice)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        browser.languages = Some(browser_asks);
        let page = browser.authorize(&request).await;
        assert!(page.body.contains(expected), "{choice}: {}", page.body);
    }

    // The last choice, on a page that speaks to the person.
    let page = browser.get("/account/security/recovery-codes/offer").await;
    assert!(page.body.contains("melden Sie sich an"), "{}", page.body);

    // Signed out, the browser decides again.
    browser.cookie = None;
    browser.languages = Some("de-DE");
    let page = browser.get("/login").await;
    assert!(
        page.body.contains("Verwende deinen Passkey"),
        "{}",
        page.body
    );
}
