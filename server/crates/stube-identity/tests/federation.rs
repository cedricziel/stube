//! Signing in through an upstream provider: PKCE, `state` bound to the
//! browser, and accounts found only by a link.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

pub mod common;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use common::Fixture;
use common::upstream::{MockUpstream, Page, UPSTREAM_CLIENT, UPSTREAM_ISSUER, Visitor, answer};
use http::StatusCode;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use stube_identity::authn::session::{Amr, SESSION_COOKIE, Session};
use stube_identity::federation::providers::{Provider, ProviderChange};
use stube_sdk::AccountId;

const START: &str = "/login/federated/kanidm";

/// Alice, linked to `alice` at the provider, and a browser.
struct Home {
    f: Fixture,
    upstream: Arc<MockUpstream>,
    provider: Provider,
    alice: AccountId,
    browser: Visitor,
}

impl Home {
    async fn new() -> Self {
        let f = Fixture::new().await;
        let upstream = MockUpstream::new();
        let provider = f.kanidm(&upstream).await;
        let alice = f.account("alice").await;
        f.linked(&provider, alice, "alice").await;
        let browser = Visitor::new(&f, &upstream);
        Self {
            f,
            upstream,
            provider,
            alice,
            browser,
        }
    }

    async fn session(&self) -> Option<Session> {
        let cookie = self.browser.cookies.get(SESSION_COOKIE)?;
        self.f.sessions().lookup(cookie).await.unwrap()
    }

    /// Goes to the provider from `uri` and comes back vouched for as `sub`.
    async fn round_trip(&mut self, uri: &str, sub: &str, claims: &serde_json::Value) -> Page {
        let sent = self.browser.get(uri).await;
        assert_eq!(sent.status, StatusCode::SEE_OTHER, "{}", sent.body);
        let callback = answer(&self.f, &self.upstream, &sent, sub, claims);
        self.browser.get(&callback).await
    }
}

#[tokio::test]
async fn linked_identity_signs_in() {
    let mut home = Home::new().await;
    let next = "/oauth/authorize?client_id=stube-web";
    let login = home
        .browser
        .get("/login?next=%2Foauth%2Fauthorize%3Fclient_id%3Dstube-web")
        .await;
    let href = "/login/federated/kanidm?next=%2Foauth%2Fauthorize%3Fclient_id%3Dstube-web";
    assert!(login.body.contains(href), "{}", login.body);
    assert!(login.body.contains("Sign in with Kanidm"));

    let sent = home.browser.get(href).await;
    let location = sent.location.as_deref().unwrap();
    assert!(location.starts_with("https://idm.example/ui/oauth2?"));
    let redirect = "https://home.example/login/federated/kanidm/callback";
    for (name, value) in [
        ("response_type", "code"),
        ("client_id", UPSTREAM_CLIENT),
        ("redirect_uri", redirect),
        ("scope", "openid profile email"),
        ("code_challenge_method", "S256"),
    ] {
        assert_eq!(sent.param(name).as_deref(), Some(value));
    }
    // Nobody asked for a new sign-in, so the provider may use its session.
    assert_eq!(sent.param("max_age"), None);

    let callback = answer(&home.f, &home.upstream, &sent, "alice", &json!({}));
    let back = home.browser.get(&callback).await;
    assert_eq!(back.status, StatusCode::SEE_OTHER, "{}", back.body);
    assert_eq!(back.location.as_deref(), Some(next));
    let session = home.session().await.unwrap();
    assert_eq!(session.account, home.alice);
    assert_eq!(session.amr, [Amr::Fed]);
    assert!(!session.restricted);
    assert!(!home.browser.cookies.contains_key("__Host-stube_fed"));

    let posted = home.upstream.posted();
    let [posted] = posted.as_slice() else {
        panic!("{posted:?}")
    };
    assert_eq!(posted.form["grant_type"], "authorization_code");
    assert_eq!(posted.form["code"], "c0de");
    assert_eq!(posted.form["redirect_uri"], redirect);
    assert!(!posted.form.contains_key("client_secret"));
    assert_eq!(
        posted.authorization.as_deref(),
        Some(
            format!(
                "Basic {}",
                STANDARD.encode("stube:s3cret%3Awith%2Fspecials")
            )
            .as_str()
        )
    );
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&posted.form["code_verifier"]));
    assert_eq!(sent.param("code_challenge"), Some(challenge));

    // The flow is spent: the same callback signs nobody in again.
    let again = home.browser.get(&callback).await;
    assert_eq!(again.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn state_mismatch_fails() {
    let mut home = Home::new().await;
    let sent = home.browser.get(START).await;
    let _ = answer(&home.f, &home.upstream, &sent, "alice", &json!({}));
    let other = URL_SAFE_NO_PAD.encode([9u8; 32]);
    for state in [other.as_str(), "", "garbage"] {
        let mut browser = home.browser.clone();
        let refused = browser
            .get(&format!("{START}/callback?code=c0de&state={state}"))
            .await;
        assert_eq!(refused.status, StatusCode::UNAUTHORIZED, "{state}");
        assert!(refused.body.contains("That sign-in did not work"));
        assert!(!browser.cookies.contains_key(SESSION_COOKIE));
    }
    assert!(home.upstream.posted().is_empty());
}

#[tokio::test]
async fn callback_in_other_browser_fails() {
    let mut home = Home::new().await;
    let sent = home.browser.get(START).await;
    let callback = answer(&home.f, &home.upstream, &sent, "alice", &json!({}));

    let mut other = home.browser.elsewhere();
    // Its own flow does not help.
    other.get(START).await;
    let refused = other.get(&callback).await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    assert!(!other.cookies.contains_key(SESSION_COOKIE));
    assert!(home.upstream.posted().is_empty());

    // The browser that started it still can.
    let mine = home.browser.get(&callback).await;
    assert_eq!(mine.status, StatusCode::SEE_OTHER, "{}", mine.body);
}

#[tokio::test]
async fn sign_in_expires_after_ten_minutes() {
    let mut home = Home::new().await;
    let sent = home.browser.get(START).await;
    let callback = answer(&home.f, &home.upstream, &sent, "alice", &json!({}));
    home.f.clock.advance(time::Duration::minutes(11));
    let late = home.browser.get(&callback).await;
    assert_eq!(late.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn answers_that_do_not_verify_sign_nobody_in() {
    let mut home = Home::new().await;
    for claims in [
        json!({ "iss": "https://evil.example" }),
        json!({ "aud": "other" }),
        json!({ "nonce": "other" }),
        json!({ "exp": 1 }),
    ] {
        let refused = home.round_trip(START, "alice", &claims).await;
        assert_eq!(refused.status, StatusCode::UNAUTHORIZED, "{claims}");
    }
    let sent = home.browser.get(START).await;
    let callback = answer(&home.f, &home.upstream, &sent, "alice", &json!({}));
    let mixed_up = home
        .browser
        .get(&format!("{callback}&iss=https%3A%2F%2Fevil.example"))
        .await;
    assert_eq!(mixed_up.status, StatusCode::UNAUTHORIZED);
    assert!(home.session().await.is_none());
}

#[tokio::test]
async fn same_email_does_not_link() {
    let mut home = Home::new().await;
    let mut tx = home.f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET email = 'alice@idm.example', email_verified = true")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let refused = home
        .round_trip(START, "mallory", &json!({ "email_verified": true }))
        .await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert!(refused.body.contains("No Stube account is linked"));
    assert!(home.session().await.is_none());
}

#[tokio::test]
async fn disabled_provider_or_account_cannot_sign_in() {
    let mut home = Home::new().await;
    let sent = home.browser.get(START).await;
    let callback = answer(&home.f, &home.upstream, &sent, "alice", &json!({}));
    let mut tx = home.f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET status = 'disabled' WHERE id = $1")
        .bind(home.alice)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let refused = home.browser.get(&callback).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);

    let sent = home.browser.get(START).await;
    let callback = answer(&home.f, &home.upstream, &sent, "alice", &json!({}));
    let off = ProviderChange {
        enabled: Some(false),
        ..ProviderChange::default()
    };
    home.f
        .providers(&home.upstream)
        .update(home.provider.id, off)
        .await
        .unwrap();
    for uri in [START, &callback, "/login/federated/unknown"] {
        let missing = home.browser.get(uri).await;
        assert_eq!(missing.status, StatusCode::NOT_FOUND, "{uri}");
    }
    let login = home.browser.get("/login").await;
    assert!(!login.body.contains("Sign in with Kanidm"));
}

/// Step-up through the provider needs a new authentication there, not the
/// session it still has for whoever sits at the browser.
#[tokio::test]
async fn step_up_needs_a_new_upstream_authentication() {
    let mut home = Home::new().await;
    let hour_ago = home.f.now().unix_timestamp() - 3600;
    let known = json!({ "auth_time": hour_ago });
    let back = home.round_trip(START, "alice", &known).await;
    assert_eq!(back.status, StatusCode::SEE_OTHER, "{}", back.body);
    // The first sign-in is only as recent as the provider says.
    let session = home.session().await.unwrap();
    assert_eq!(session.auth_time.unix_timestamp(), hour_ago);

    // A signed-in browser, and a request that asks for it.
    let mut fresh = home.browser.elsewhere();
    let asked = format!("{START}?next=%2Foauth%2Fauthorize%3Fmax_age%3D0");
    assert_eq!(
        fresh.get(&asked).await.param("max_age").as_deref(),
        Some("0")
    );
    assert_eq!(
        home.browser.get(START).await.param("max_age").as_deref(),
        Some("0")
    );
    for claims in [&known, &json!({ "auth_time": null })] {
        let refused = home.round_trip(&asked, "alice", claims).await;
        assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
        assert!(refused.body.contains("Use your passkey or password"));
        // The other ways still lead to what asked for the step-up.
        assert_eq!(refused.field("next"), "/oauth/authorize?max_age=0");
    }
    let back = home.round_trip(START, "alice", &json!({})).await;
    assert_eq!(back.status, StatusCode::SEE_OTHER);
    let session = home.session().await.unwrap();
    assert_eq!(session.auth_time, home.f.now());
}

#[tokio::test]
async fn unreachable_provider_leaves_the_other_ways() {
    let mut home = Home::new().await;
    home.upstream.serve_discovery(
        UPSTREAM_ISSUER,
        &json!({ "issuer": "https://evil.example" }),
    );
    let page = home.browser.get(START).await;
    assert_eq!(page.status, StatusCode::BAD_GATEWAY);
    assert!(page.body.contains("Continue with password"));
}
