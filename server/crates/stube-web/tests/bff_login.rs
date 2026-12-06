//! BFF sign-in end to end (design D16): `/bff/login`, identity's
//! authorization endpoint, `/bff/callback` and `/bff/session`.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::{Browser, Harness, ORIGIN};
use http::StatusCode;

/// A member of "Home" signed in to identity's pages with a passkey.
async fn alice(h: &Harness) -> (Browser, stube_sdk::HouseholdId, stube_sdk::AccountId) {
    let household = h.household("Home").await;
    let account = h.account("alice").await;
    h.member(household, account, "member").await;
    (h.signed_in(account).await, household, account)
}

/// Signs `browser` in to the web desktop through `/bff/login?{query}`.
async fn sign_in(h: &Harness, browser: &mut Browser, query: &str) -> common::Answer {
    let callback = h.sign_in_until_callback(browser, query).await;
    h.get(browser, callback.location().unwrap()).await
}

#[tokio::test]
async fn passkey_login_sets_strict_cookie_and_redirects() {
    let h = Harness::new().await;
    let (mut browser, _, _) = alice(&h).await;

    let done = sign_in(&h, &mut browser, "return_to=%2Fapp%2Ffiles%3Fsort%3Dname").await;
    assert_eq!(done.status, StatusCode::SEE_OTHER, "{}", done.body);
    assert_eq!(done.location(), Some("/app/files?sort=name"));
    assert_eq!(done.headers["cache-control"], "no-store");
    let cookies = done.set_cookies();
    let session = cookies
        .iter()
        .find(|c| c.starts_with("__Host-stube_web="))
        .unwrap();
    let (pair, attributes) = session.split_once("; ").unwrap();
    assert_eq!(
        attributes,
        "Path=/; Max-Age=7776000; HttpOnly; Secure; SameSite=Strict"
    );
    // 256 random bits.
    assert_eq!(pair.len(), "__Host-stube_web=".len() + 43);
    // The flow is over: its cookie is cleared.
    assert!(
        cookies
            .iter()
            .any(|c| c.starts_with("__Host-stube_web_flow_") && c.contains("Max-Age=0"))
    );
    assert!(
        !browser
            .jar
            .keys()
            .any(|k| k.starts_with("__Host-stube_web_flow_"))
    );
    assert_eq!(h.web_sessions().await, 1);
}

#[tokio::test]
async fn state_without_flow_cookie_creates_no_session() {
    let h = Harness::new().await;
    let (mut browser, _, _) = alice(&h).await;
    let callback = h.sign_in_until_callback(&mut browser, "").await;
    browser
        .jar
        .retain(|k, _| !k.starts_with("__Host-stube_web_flow_"));

    let answer = h.get(&mut browser, callback.location().unwrap()).await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert!(answer.body.contains("Try again"), "{}", answer.body);
    // A popup whose flow is gone still reports the failure to the shell.
    assert!(
        answer.body.contains("data-purpose=\"\" data-ok=\"false\""),
        "{}",
        answer.body
    );
    assert!(
        !answer
            .set_cookies()
            .iter()
            .any(|c| c.starts_with("__Host-stube_web="))
    );
    assert_eq!(h.web_sessions().await, 0);

    // Another browser's flow cookie does not fit this state either.
    let mut other = h.signed_in(h.account("bob").await).await;
    let _ = h.get(&mut other, "/bff/login").await;
    let mut mixed = browser.clone();
    mixed.jar.extend(other.jar.clone());
    let answer = h.get(&mut mixed, callback.location().unwrap()).await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.web_sessions().await, 0);
}

#[tokio::test]
async fn reused_callback_creates_no_session() {
    let h = Harness::new().await;
    let (mut browser, _, _) = alice(&h).await;
    let callback = h.sign_in_until_callback(&mut browser, "").await;
    let replayer = browser.clone();

    let first = h.get(&mut browser, callback.location().unwrap()).await;
    assert_eq!(first.status, StatusCode::SEE_OTHER);
    assert_eq!(h.web_sessions().await, 1);

    // The same callback again, with the flow cookie the browser had then.
    let mut replayer = replayer;
    let again = h.get(&mut replayer, callback.location().unwrap()).await;
    assert_eq!(again.status, StatusCode::BAD_REQUEST, "{}", again.body);
    assert!(
        !again
            .set_cookies()
            .iter()
            .any(|c| c.starts_with("__Host-stube_web="))
    );
    assert_eq!(h.web_sessions().await, 1);
}

#[tokio::test]
async fn account_without_household_sees_reason() {
    let h = Harness::new().await;
    let account = h.account("carol").await;
    let mut browser = h.signed_in(account).await;
    let login = h.get(&mut browser, "/bff/login").await;
    let denied = h.get(&mut browser, login.location().unwrap()).await;
    assert_eq!(denied.status, StatusCode::SEE_OTHER, "{}", denied.body);
    let callback = denied.location().unwrap();
    assert!(callback.contains("error=access_denied"), "{callback}");
    // Declining is not the missing household.
    let mut declined = callback.replace("error_description=", "x=");
    declined.push_str("&error_description=declined");
    let mut copy = browser.clone();
    let answer = h.get(&mut copy, &declined).await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert!(!answer.body.contains("not a member"), "{}", answer.body);

    let answer = h.get(&mut browser, callback).await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert!(
        answer.body.contains("not a member of a household"),
        "{}",
        answer.body
    );
    assert!(answer.body.contains("Try again"));
    assert_eq!(h.web_sessions().await, 0);
}

#[tokio::test]
async fn responses_never_contain_tokens() {
    let h = Harness::new().await;
    let (mut browser, _, _) = alice(&h).await;
    let callback = h.sign_in_until_callback(&mut browser, "mode=popup").await;
    let done = h.get(&mut browser, callback.location().unwrap()).await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.body);
    let session = h.get(&mut browser, "/bff/session").await;

    for answer in [&done, &session] {
        let everything = format!("{:?} {}", answer.headers, answer.body);
        for marker in [
            "stube_rt_",
            "eyJ",
            "refresh_token",
            "access_token",
            "id_token",
        ] {
            assert!(!everything.contains(marker), "{marker} in {everything}");
        }
    }
    // The popup reports and closes; its only script is allowed by hash.
    assert!(done.body.contains("BroadcastChannel(\"stube-bff\")"));
    assert!(
        done.body
            .contains("data-purpose=\"household\" data-ok=\"true\"")
    );
    let csp = done.headers["content-security-policy"].to_str().unwrap();
    assert!(
        csp.starts_with("default-src 'none'; script-src 'sha256-"),
        "{csp}"
    );
    // Stored refresh tokens are sealed.
    let mut tx = h.db().instance_tx().await.unwrap();
    let sealed: Vec<u8> = sqlx::query_scalar("SELECT refresh_sealed FROM core.web_sessions")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(!String::from_utf8_lossy(&sealed).contains("stube_rt_"));
}

#[tokio::test]
async fn session_returns_csrf_token() {
    let h = Harness::new().await;
    let (mut browser, household, account) = alice(&h).await;
    sign_in(&h, &mut browser, "").await;

    let answer = h.get(&mut browser, "/bff/session").await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.headers["cache-control"], "no-store");
    let session = answer.json();
    assert_eq!(session["account_id"], account.to_string());
    assert_eq!(session["household_id"], household.to_string());
    assert_eq!(session["display_name"], "Alice");
    // base64url of an HMAC-SHA256.
    let csrf = session["csrf_token"].as_str().unwrap();
    assert_eq!(csrf.len(), 43);
    assert!(
        csrf.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    );
    // Stable for the session.
    assert_eq!(
        h.get(&mut browser, "/bff/session").await.json()["csrf_token"],
        csrf
    );
    assert_eq!(session["admin"], serde_json::Value::Null);
    assert_eq!(session["idle_expires_at"], "2027-01-29T08:00:00Z");

    // Signing in again replaces the browser's session.
    sign_in(&h, &mut browser, "").await;
    assert_eq!(h.web_sessions().await, 1);

    // Another session gets another token.
    let mut second = h.signed_in(account).await;
    sign_in(&h, &mut second, "").await;
    let other = h.get(&mut second, "/bff/session").await.json();
    assert_ne!(other["csrf_token"], csrf);
}

#[tokio::test]
async fn session_names_role_and_scopes() {
    let h = Harness::new().await;
    let household = h.household("Home").await;
    let owner = h.account("olga").await;
    h.member(household, owner, "owner").await;
    let mut browser = h.signed_in(owner).await;
    sign_in(&h, &mut browser, "").await;

    let session = h.get(&mut browser, "/bff/session").await.json();
    assert_eq!(session["role"], "owner");
    assert_eq!(
        session["scopes"],
        serde_json::json!([
            "openid",
            "profile",
            "email",
            "offline_access",
            "core:read",
            "core:write",
            "core:admin"
        ])
    );

    // A member's grant leaves `core:admin` out.
    let (mut member, _, _) = {
        let account = h.account("mia").await;
        h.member(household, account, "member").await;
        (h.signed_in(account).await, household, account)
    };
    sign_in(&h, &mut member, "").await;
    let session = h.get(&mut member, "/bff/session").await.json();
    assert_eq!(session["role"], "member");
    assert!(
        !session["scopes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s == "core:admin")
    );
}

#[tokio::test]
async fn session_without_cookie_is_401_problem() {
    let h = Harness::new().await;
    let (mut browser, _, _) = alice(&h).await;
    for jar in [None, Some("forged")] {
        let mut b = browser.clone();
        if let Some(value) = jar {
            b.jar.insert("__Host-stube_web".into(), value.into());
        }
        let answer = h.get(&mut b, "/bff/session").await;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
        assert_eq!(answer.headers["content-type"], "application/problem+json");
        assert_eq!(answer.headers["cache-control"], "no-store");
        assert_eq!(answer.json()["type"], "urn:stube:problem:unauthenticated");
    }

    // Use slides the idle deadline; 14 days without use end the session.
    sign_in(&h, &mut browser, "").await;
    for _ in 0..2 {
        h.clock.advance(time::Duration::days(13));
        assert_eq!(
            h.get(&mut browser, "/bff/session").await.status,
            StatusCode::OK
        );
    }
    h.clock.advance(time::Duration::days(14));
    assert_eq!(
        h.get(&mut browser, "/bff/session").await.status,
        StatusCode::UNAUTHORIZED
    );
    let _ = ORIGIN;
}
