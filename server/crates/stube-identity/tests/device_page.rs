//! `/device`: a person compares the code on their TV and answers.

pub mod common;

use common::device::{Codes, Tv, poll, start};
use common::oauth::{Answer, Browser, claims, refresh};
use http::{Method, StatusCode};
use stube_identity::accounts::Accounts;
use stube_identity::oauth::clients::TV_CLIENT_ID as TV;
use stube_identity::tokens::verify::Resource;
use stube_sdk::Role;
use time::Duration;

const QUESTION: &str = "Is this the code on your TV?";
const GONE: &str = "This code no longer works.";

/// Opens the page and presses its button with `code` in the field.
async fn enter(browser: &Browser, code: &str) -> Answer {
    let page = browser.get("/device").await;
    let form = [("csrf", &*page.field("csrf")), ("user_code", code)];
    browser.post("/device", &form).await
}

/// Answers the second page with `decision`.
async fn decide(browser: &Browser, page: &Answer, decision: &str, household: &str) -> Answer {
    let form = [
        ("csrf", &*page.field("csrf")),
        ("request", &*page.field("request")),
        ("user_code", &*page.field("user_code")),
        ("household", household),
        ("decision", decision),
    ];
    browser.post("/device/decision", &form).await
}

async fn polled(tv: &Tv, codes: &Codes) -> String {
    let answer = poll(&tv.router, TV, &codes.device).await;
    answer.error().unwrap_or("tokens").to_owned()
}

#[tokio::test]
async fn opening_the_link_changes_nothing() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    let link = format!("/device?user_code={}", codes.user);
    let mut browser = tv.browser().await;

    let page = browser.get(&link).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains(QUESTION) && page.body.contains(&codes.user));
    assert!(page.body.contains("a device that is in front of you"));
    // Nothing is said about the request before the press.
    assert!(!page.body.contains("Stube TV"));
    assert_eq!(polled(&tv, &codes).await, "authorization_pending");

    // A code that could not be one is dropped, not shown.
    let page = browser.get("/device?user_code=%3Cb%3Ehello").await;
    assert!(!page.body.contains("hello") && !page.body.contains(QUESTION));

    browser.cookie = None;
    let away = browser.get(&link).await;
    assert_eq!(away.status, StatusCode::SEE_OTHER);
    assert_eq!(away.param("next").unwrap(), link);
}

#[tokio::test]
async fn allowed_code_signs_the_device_in() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    let browser = tv.browser().await;

    let page = enter(&browser, &codes.user.to_lowercase()).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    // Beside the buttons, not only in the form's hidden field.
    let shown = format!(">{}</p>", codes.user);
    for said in [
        QUESTION,
        &shown,
        "<strong>Stube TV</strong>",
        "<strong>Home</strong>",
        "See your photos and videos",
        "Listen to your music",
        "a device that is in front of you",
    ] {
        assert!(page.body.contains(said), "{said}: {}", page.body);
    }
    assert_eq!(polled(&tv, &codes).await, "authorization_pending");

    let home = tv.household.to_string();
    let done = decide(&browser, &page, "allow", &home).await;
    assert_eq!(done.status, StatusCode::OK);
    assert!(done.body.contains("Your TV signs in now."));
    assert!(done.body.contains("You can close this page."));
    let again = decide(&browser, &page, "allow", &home).await;
    assert!(again.body.contains(GONE));

    tv.fx.clock.advance(Duration::seconds(5));
    let answer = poll(&tv.router, TV, &codes.device).await;
    let (claims, _) = claims(&answer.str("access_token"), &tv.fx.jwks().await);
    assert_eq!(claims["hh"], home);
}

#[tokio::test]
async fn the_page_says_that_the_device_learns_the_names() {
    const NAMES: &str = "See your name and the name of your household";
    let tv = Tv::new().await;
    let browser = tv.browser().await;
    let without = tv.start().await;
    let page = enter(&browser, &without.user).await;
    assert!(!page.body.contains(NAMES), "{}", page.body);

    let scopes = "photos:read openid profile";
    let codes = Codes::of(&start(&tv.router, TV, scopes).await);
    let page = enter(&browser, &codes.user).await;
    assert_eq!(page.body.matches("<li>").count(), 2, "{}", page.body);
    assert!(page.body.contains(NAMES), "{}", page.body);
}

#[tokio::test]
async fn the_person_chooses_the_household() {
    let tv = Tv::new().await;
    let cabin = tv.fx.household("Cabin").await;
    let strangers = tv.fx.household("Strangers").await;
    tv.fx.member(cabin, tv.account, "guest").await;
    let browser = tv.browser().await;
    let codes = tv.start().await;

    let page = enter(&browser, &codes.user).await;
    assert!(page.body.contains("Cabin") && page.body.contains("Home"));
    assert!(!page.body.contains("Strangers"));
    let refused = decide(&browser, &page, "allow", &strangers.to_string()).await;
    assert_ne!(refused.status, StatusCode::OK);
    assert_eq!(polled(&tv, &codes).await, "authorization_pending");

    let page = enter(&browser, &codes.user).await;
    decide(&browser, &page, "allow", &cabin.to_string()).await;
    tv.fx.clock.advance(Duration::seconds(5));
    let answer = poll(&tv.router, TV, &codes.device).await;
    let (claims, _) = claims(&answer.str("access_token"), &tv.fx.jwks().await);
    assert_eq!(claims["hh"], cabin.to_string());
}

#[tokio::test]
async fn refused_code_signs_nothing_in() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    let browser = tv.browser().await;
    let page = enter(&browser, &codes.user).await;
    let done = decide(&browser, &page, "deny", "").await;
    assert!(done.body.contains("Nothing was allowed."));
    assert_eq!(polled(&tv, &codes).await, "access_denied");
}

#[tokio::test]
async fn eleventh_wrong_code_rate_limited() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    let mut browser = tv.browser().await;
    // A right code does not count.
    for _ in 0..3 {
        assert_eq!(enter(&browser, &codes.user).await.status, StatusCode::OK);
    }
    for _ in 0..10 {
        let page = enter(&browser, "BBBB-BBBB").await;
        assert_eq!(page.status, StatusCode::BAD_REQUEST);
        assert!(page.body.contains("No device is waiting with this code."));
    }
    let full = enter(&browser, &codes.user).await;
    assert_eq!(full.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(!full.body.contains("Stube TV"));

    // The same sign-in from elsewhere, and the same address with a new sign-in.
    browser.host = 11;
    let moved = enter(&browser, &codes.user).await;
    assert_eq!(moved.status, StatusCode::TOO_MANY_REQUESTS);
    let neighbour = tv.browser().await;
    let same_address = enter(&neighbour, &codes.user).await;
    assert_eq!(same_address.status, StatusCode::TOO_MANY_REQUESTS);

    let mut elsewhere = tv.browser().await;
    elsewhere.host = 12;
    assert_eq!(enter(&elsewhere, &codes.user).await.status, StatusCode::OK);
}

#[tokio::test]
async fn forged_answers_are_refused() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    let browser = tv.browser().await;
    let page = enter(&browser, &codes.user).await;
    let home = tv.household.to_string();
    let entry = browser.get("/device").await.field("csrf");
    let answer = |csrf| {
        [
            ("csrf", csrf),
            ("request", page.field("request")),
            ("household", home.clone()),
            ("decision", "allow".to_owned()),
        ]
    };
    // No token, the other form's token, and another site.
    for csrf in [String::new(), entry.clone()] {
        let form = answer(csrf);
        let form = form.each_ref().map(|(name, value)| (*name, value.as_str()));
        let refused = browser.post("/device/decision", &form).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN);
    }
    let form = answer(page.field("csrf"));
    let form = form.each_ref().map(|(name, value)| (*name, value.as_str()));
    let foreign = "https://evil.example";
    let refused = browser.post_from(foreign, "/device/decision", &form).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    let form = [("csrf", ""), ("user_code", &*codes.user)];
    let refused = browser.post("/device", &form).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(polled(&tv, &codes).await, "authorization_pending");

    // Another person cannot answer what this one looked up.
    let other = tv.fx.account("bob").await;
    tv.fx.member(tv.household, other, "member").await;
    let mut theirs = tv.browser().await;
    theirs.sign_in(&tv.fx, other).await;
    let own = enter(&theirs, &codes.user).await;
    let form = [
        ("csrf", &*own.field("csrf")),
        ("request", &*page.field("request")),
        ("household", &*home),
        ("decision", "allow"),
    ];
    let refused = theirs.post("/device/decision", &form).await;
    assert!(refused.body.contains(GONE));
}

#[tokio::test]
async fn the_apps_name_is_plain_text() {
    let tv = Tv::new().await;
    let mut tx = tv.fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.oauth_clients SET name = '<b>Trust me</b>' WHERE id = $1")
        .bind(TV)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let codes = tv.start().await;
    let page = enter(&tv.browser().await, &codes.user).await;
    assert!(page.body.contains("Trust me") && !page.body.contains("<b>Trust"));
}

#[tokio::test]
async fn a_signed_out_person_signs_in_again_first() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    let mut browser = tv.browser().await;
    let page = enter(&browser, &codes.user).await;
    let owner = tv.fx.account("olga").await;
    tv.fx.member(tv.household, owner, "owner").await;
    tv.fx.clock.advance(Duration::seconds(1));
    Accounts::new(tv.fx.db().clone())
        .sign_out_member(tv.household, owner, tv.account, false, tv.fx.now())
        .await
        .unwrap();

    let home = tv.household.to_string();
    let link = format!("/device?user_code={}", codes.user);
    let answers = [
        decide(&browser, &page, "allow", &home).await,
        enter(&browser, &codes.user).await,
        decide(&browser, &page, "switch", &home).await,
    ];
    for answer in answers {
        assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
        assert_eq!(answer.param("next").unwrap(), link);
    }
    assert_eq!(polled(&tv, &codes).await, "authorization_pending");
    tv.fx.clock.advance(Duration::seconds(1));
    browser.sign_in(&tv.fx, tv.account).await;
    assert_eq!(enter(&browser, &codes.user).await.status, StatusCode::OK);
}

#[tokio::test]
async fn somebody_without_a_household_allows_nothing() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    let alone = tv.fx.account("carol").await;
    let mut browser = tv.browser().await;
    browser.sign_in(&tv.fx, alone).await;
    let page = enter(&browser, &codes.user).await;
    assert_eq!(page.status, StatusCode::FORBIDDEN);
    assert!(page.body.contains("You are in no household."));
}

#[tokio::test]
async fn the_page_speaks_german() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    let mut browser = tv.browser().await;
    browser.languages = Some("de");
    let page = enter(&browser, &codes.user).await;
    for said in [
        "lang=\"de\"",
        "Ist das der Code auf deinem Fernseher?",
        "im Haushalt <strong>Home</strong> anmelden.",
        "Deine Musik hören",
    ] {
        assert!(page.body.contains(said), "{said}: {}", page.body);
    }
}

#[tokio::test]
async fn signing_the_tv_out_ends_its_access() {
    let tv = Tv::new().await;
    let codes = tv.start().await;
    let browser = tv.browser().await;
    let page = enter(&browser, &codes.user).await;
    decide(&browser, &page, "allow", &tv.household.to_string()).await;
    let answer = poll(&tv.router, TV, &codes.device).await;
    let verifier = tv.fx.token_verifier(Resource::Api);
    let access = answer.str("access_token");
    assert!(verifier.verify(&access).await.is_ok());

    let api = tv.fx.api().await;
    let home = Some((tv.household, Role::Member));
    let person = tv
        .fx
        .principal(tv.account, home, &["core:read", "core:write"]);
    let listed = api.get(&person, "/me/sessions").await;
    let items = listed.body["items"].as_array().unwrap();
    let shown = items.iter().find(|item| item["client_id"] == TV).unwrap();
    assert_eq!(shown["client"], "Stube TV");
    assert_eq!(shown["household"], "Home");
    let path = format!("/me/sessions/{}", shown["id"].as_str().unwrap());
    let ended = api.send(&person, Method::DELETE, &path, None, &[]).await;
    assert_eq!(ended.status, StatusCode::NO_CONTENT, "{}", ended.text);

    assert!(verifier.verify(&access).await.is_err());
    let again = refresh(&tv.router, TV, &answer.str("refresh_token")).await;
    assert_eq!(again.error(), Some("invalid_grant"));
}
