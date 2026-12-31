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
use stube_identity::authn::session::{Amr, NewSession, SESSION_COOKIE, Session};
use stube_identity::authn::totp::TotpSecret;
use stube_identity::clock::Clock;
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
    assert_eq!(flow_cookies(&home.browser).len(), 0);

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

/// The cookies of sign-ins `browser` has not come back from.
fn flow_cookies(browser: &Visitor) -> Vec<&String> {
    let names = browser.cookies.keys();
    names.filter(|name| name.contains("stube_fed")).collect()
}

#[tokio::test]
async fn two_tabs_sign_in_side_by_side() {
    let mut home = Home::new().await;
    let first = home.browser.get(START).await;
    let second = home.browser.get(START).await;
    for (sent, left) in [(&first, 1), (&second, 0)] {
        let callback = answer(&home.f, &home.upstream, sent, "alice", &json!({}));
        let back = home.browser.get(&callback).await;
        assert_eq!(back.status, StatusCode::SEE_OTHER, "{}", back.body);
        assert_eq!(flow_cookies(&home.browser).len(), left);
    }
}

/// Any website can send a browser to a callback.
#[tokio::test]
async fn callback_of_no_sign_in_leaves_the_others_alone() {
    let mut home = Home::new().await;
    let sent = home.browser.get(START).await;
    let other = URL_SAFE_NO_PAD.encode([9u8; 32]);
    for state in [other.as_str(), "", "garbage"] {
        let refused = home
            .browser
            .get(&format!("{START}/callback?code=c0de&state={state}"))
            .await;
        assert_eq!(refused.status, StatusCode::UNAUTHORIZED, "{state}");
    }
    let callback = answer(&home.f, &home.upstream, &sent, "alice", &json!({}));
    let back = home.browser.get(&callback).await;
    assert_eq!(back.status, StatusCode::SEE_OTHER, "{}", back.body);
}

#[tokio::test]
async fn browser_keeps_only_the_latest_sign_ins() {
    let mut home = Home::new().await;
    let oldest = home.browser.get(START).await;
    let mut latest = Vec::new();
    for _ in 0..5 {
        latest.push(home.browser.get(START).await);
        assert!(flow_cookies(&home.browser).len() <= 5);
    }
    let callback = answer(&home.f, &home.upstream, &oldest, "alice", &json!({}));
    let forgotten = home.browser.get(&callback).await;
    assert_eq!(forgotten.status, StatusCode::UNAUTHORIZED);
    for sent in &latest {
        let callback = answer(&home.f, &home.upstream, sent, "alice", &json!({}));
        let back = home.browser.get(&callback).await;
        assert_eq!(back.status, StatusCode::SEE_OTHER, "{}", back.body);
    }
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

/// Any website can make a browser request these addresses, so a start nobody
/// can finish costs its visitors nothing.
#[tokio::test]
async fn start_at_no_provider_counts_nothing() {
    let mut home = Home::new().await;
    let off = ProviderChange {
        enabled: Some(false),
        ..ProviderChange::default()
    };
    let providers = home.f.providers(&home.upstream);
    providers.update(home.provider.id, off).await.unwrap();
    let fetched = home.upstream.fetched();
    for n in 0..=60 {
        for uri in ["/login/federated/unknown", START] {
            let page = home.browser.get(uri).await;
            assert_eq!(page.status, StatusCode::NOT_FOUND, "{uri} {n}");
        }
    }
    assert_eq!(home.upstream.fetched(), fetched);

    let passkey = home.browser.post("/login/passkey/start", &[]).await;
    assert_eq!(passkey.status, StatusCode::OK, "{}", passkey.body);
    let on = ProviderChange {
        enabled: Some(true),
        ..ProviderChange::default()
    };
    providers.update(home.provider.id, on).await.unwrap();
    let sent = home.browser.get(START).await;
    assert_eq!(sent.status, StatusCode::SEE_OTHER, "{}", sent.body);
}

#[tokio::test]
async fn upstream_starts_are_limited_apart_from_passkeys() {
    let mut home = Home::new().await;
    for n in 0..60 {
        let sent = home.browser.get(START).await;
        assert_eq!(sent.status, StatusCode::SEE_OTHER, "{n}: {}", sent.body);
    }
    let fetched = home.upstream.fetched();
    let limited = home.browser.get(START).await;
    assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(home.upstream.fetched(), fetched);

    let passkey = home.browser.post("/login/passkey/start", &[]).await;
    assert_eq!(passkey.status, StatusCode::OK, "{}", passkey.body);
}

/// An image or a script on another website cannot start a sign-in; following
/// a link can, and so can a browser that does not say what it is doing.
#[tokio::test]
async fn only_a_navigation_starts_a_sign_in() {
    let mut home = Home::new().await;
    let fetched = home.upstream.fetched();
    for mode in ["no-cors", "cors", "same-origin", "websocket"] {
        home.browser.fetch_mode = Some(mode);
        for uri in [START, LINK] {
            let refused = home.browser.get(uri).await;
            assert_eq!(refused.status, StatusCode::FORBIDDEN, "{uri} {mode}");
        }
        assert!(home.browser.cookies.is_empty(), "{mode}");
    }
    assert_eq!(home.upstream.fetched(), fetched);
    for mode in [Some("navigate"), None] {
        home.browser.fetch_mode = mode;
        let sent = home.browser.get(START).await;
        assert_eq!(sent.status, StatusCode::SEE_OTHER, "{mode:?}");
    }
}

#[tokio::test]
async fn frame_starts_no_sign_in() {
    let mut home = Home::new().await;
    let fetched = home.upstream.fetched();
    home.browser.fetch_mode = Some("navigate");
    for dest in ["iframe", "frame", "object", "embed"] {
        home.browser.fetch_dest = Some(dest);
        for uri in [START, LINK] {
            let refused = home.browser.get(uri).await;
            assert_eq!(refused.status, StatusCode::FORBIDDEN, "{uri} {dest}");
        }
        assert!(home.browser.cookies.is_empty(), "{dest}");
    }
    assert_eq!(home.upstream.fetched(), fetched);
    home.browser.fetch_dest = Some("document");
    let sent = home.browser.get(START).await;
    assert_eq!(sent.status, StatusCode::SEE_OTHER);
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

/// A form of `page`, posted by `browser` with the fields in `names`.
async fn submit(browser: &mut Visitor, uri: &str, page: &Page, names: &[&str]) -> Page {
    let fields: Vec<(&str, String)> = names.iter().map(|name| (*name, page.field(name))).collect();
    let fields: Vec<(&str, &str)> = fields.iter().map(|(n, v)| (*n, v.as_str())).collect();
    browser.post(uri, &fields).await
}

/// A full session of `account`.
fn signed_in(account: AccountId, auth_time: time::OffsetDateTime) -> NewSession {
    NewSession {
        account,
        restricted: false,
        amr: vec![Amr::Hwk],
        auth_time,
        ip: None,
        user_agent: None,
    }
}

const LINK: &str = "/account/link/kanidm";
const SECURITY: &str = "/account/security";

impl Home {
    /// The accounts linked to an identity, by subject.
    async fn links(&self) -> Vec<(String, AccountId)> {
        let mut tx = self.f.db().instance_tx().await.unwrap();
        let links =
            sqlx::query_as("SELECT sub, account_id FROM core.federated_identities ORDER BY sub")
                .fetch_all(tx.conn())
                .await
                .unwrap();
        tx.commit().await.unwrap();
        links
    }

    /// Bob, signed in to a browser of his own at `auth_time`.
    async fn bob(&mut self, auth_time: time::OffsetDateTime) -> AccountId {
        let bob = self.f.account("bob").await;
        self.browser = self.sign_in(bob, auth_time).await;
        bob
    }

    async fn sign_in(&self, account: AccountId, auth_time: time::OffsetDateTime) -> Visitor {
        let new = signed_in(account, auth_time);
        let (cookie, _) = self.f.sessions().create(new).await.unwrap();
        let mut browser = self.browser.elsewhere();
        browser
            .cookies
            .insert(SESSION_COOKIE.to_owned(), cookie.expose().to_owned());
        browser
    }
}

#[tokio::test]
async fn confirmed_identity_is_linked_and_signs_in() {
    let mut home = Home::new().await;
    let bob = home.bob(home.f.now()).await;
    let page = home.browser.get(SECURITY).await;
    assert!(page.body.contains(LINK), "{}", page.body);

    let ask = home
        .round_trip(LINK, "bob", &json!({ "preferred_username": "bob@idm" }))
        .await;
    assert_eq!(ask.status, StatusCode::OK, "{}", ask.body);
    for shown in ["Link Kanidm?", "bob@idm", "(alice@idm.example)"] {
        assert!(ask.body.contains(shown), "{}", ask.body);
    }
    // Nothing is stored before the person confirms.
    assert_eq!(home.links().await.len(), 1);

    let linked = submit(&mut home.browser, LINK, &ask, &["csrf", "identity"]).await;
    assert_eq!(
        linked.location.as_deref(),
        Some(SECURITY),
        "{}",
        linked.body
    );
    assert_eq!(home.links().await[1], ("bob".to_owned(), bob));
    let page = home.browser.get(SECURITY).await;
    assert!(page.body.contains("Unlink Kanidm"), "{}", page.body);

    home.browser = home.browser.elsewhere();
    home.round_trip(START, "bob", &json!({})).await;
    assert_eq!(home.session().await.unwrap().account, bob);
}

#[tokio::test]
async fn link_requires_recent_auth() {
    let mut home = Home::new().await;
    let signed_out = home.browser.get(LINK).await;
    assert_eq!(signed_out.location.as_deref(), Some("/login"));

    home.bob(home.f.now() - time::Duration::minutes(11)).await;
    let stale = home.browser.get(LINK).await;
    assert_eq!(
        stale.location.as_deref(),
        Some("/login?next=%2Faccount%2Fsecurity")
    );

    // It may also go stale at the provider or on the confirmation page.
    let bob = home.session().await.unwrap().account;
    home.browser = home.sign_in(bob, home.f.now()).await;
    let ask = home.round_trip(LINK, "bob", &json!({})).await;
    home.f.clock.advance(time::Duration::minutes(11));
    let late = submit(&mut home.browser, LINK, &ask, &["csrf", "identity"]).await;
    assert_eq!(late.location.as_deref(), Some("/login"));
    let bob = home.session().await.unwrap().account;
    let session = home.session().await.unwrap().id;
    let mut tx = home.f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.sessions SET auth_time = $2 WHERE id = $1")
        .bind(session)
        .bind(home.f.now())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let old = submit(&mut home.browser, LINK, &ask, &["csrf", "identity"]).await;
    assert_eq!(old.status, StatusCode::UNPROCESSABLE_ENTITY);

    // A recovery code opens no way to link.
    let new = NewSession {
        restricted: true,
        ..signed_in(bob, home.f.now())
    };
    let (cookie, _) = home.f.sessions().create(new).await.unwrap();
    home.browser
        .cookies
        .insert(SESSION_COOKIE.to_owned(), cookie.expose().to_owned());
    let gated = home.browser.get(LINK).await;
    assert_eq!(gated.location.as_deref(), Some(SECURITY));
    assert_eq!(home.links().await.len(), 1);
}

#[tokio::test]
async fn link_csrf_creates_nothing() {
    let mut home = Home::new().await;
    let mallory = home.f.account("mallory").await;
    let mut attacker = home.sign_in(mallory, home.f.now()).await;
    let bob = home.bob(home.f.now()).await;

    // The victim's browser opens the attacker's callback.
    let sent = attacker.get(LINK).await;
    let callback = answer(&home.f, &home.upstream, &sent, "mallory", &json!({}));
    let refused = home.browser.get(&callback).await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);

    // The attacker's own form does not work in the victim's session, not
    // even with the victim's CSRF token.
    let theirs = attacker.get(&callback).await;
    let mine = home.round_trip(LINK, "bob", &json!({})).await;
    let forged = home
        .browser
        .post(
            LINK,
            &[
                ("csrf", &theirs.field("csrf")),
                ("identity", &mine.field("identity")),
            ],
        )
        .await;
    assert_eq!(forged.status, StatusCode::FORBIDDEN);
    let forged = home
        .browser
        .post(
            LINK,
            &[
                ("csrf", &mine.field("csrf")),
                ("identity", &theirs.field("identity")),
            ],
        )
        .await;
    assert_eq!(forged.status, StatusCode::UNPROCESSABLE_ENTITY);

    // Somebody else signing in to the browser on the way ends the link.
    let sent = home.browser.get(LINK).await;
    let callback = answer(&home.f, &home.upstream, &sent, "bob", &json!({}));
    let other = home.sign_in(mallory, home.f.now()).await;
    home.browser.cookies.extend(other.cookies);
    let refused = home.browser.get(&callback).await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    assert!(
        home.links()
            .await
            .iter()
            .all(|(_, owner)| *owner != bob && *owner != mallory)
    );
}

#[tokio::test]
async fn identity_linked_elsewhere_conflicts() {
    let mut home = Home::new().await;
    home.bob(home.f.now()).await;
    let ask = home.round_trip(LINK, "alice", &json!({})).await;
    let refused = submit(&mut home.browser, LINK, &ask, &["csrf", "identity"]).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert!(refused.body.contains("already linked to somebody else"));
    assert_eq!(home.links().await, [("alice".to_owned(), home.alice)]);
}

#[tokio::test]
async fn only_sign_in_cannot_be_unlinked() {
    let mut home = Home::new().await;
    home.browser = home.sign_in(home.alice, home.f.now()).await;
    let unlink = async |home: &mut Home| {
        let page = home.browser.get(SECURITY).await;
        let start = page.body.find("/account/security/identities/").unwrap();
        let action = page.body[start..].split('"').next().unwrap().to_owned();
        let form = page.body.find("data-form=\"identity-delete\"").unwrap();
        let csrf = page.body[form..].split("value=\"").nth(1).unwrap();
        let csrf = csrf.split('"').next().unwrap().to_owned();
        home.browser.post(&action, &[("csrf", &csrf)]).await
    };
    let refused = unlink(&mut home).await;
    assert_eq!(refused.status, StatusCode::CONFLICT);
    assert!(refused.body.contains("only way to sign in"));

    let secret = TotpSecret::generate().unwrap();
    let code = secret.code_at(home.f.clock.now_unix());
    home.f
        .passwords()
        .set(home.alice, "correct horse battery", &secret, &code)
        .await
        .unwrap();
    let gone = unlink(&mut home).await;
    assert_eq!(gone.location.as_deref(), Some(SECURITY), "{}", gone.body);
    assert_eq!(home.links().await.len(), 0);
}

#[tokio::test]
async fn linking_is_german_for_a_formal_account() {
    let mut home = Home::new().await;
    let bob = home.bob(home.f.now()).await;
    let mut tx = home.f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET language = 'de-x-formal' WHERE id = $1")
        .bind(bob)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let page = home.browser.get(SECURITY).await;
    for text in [
        "Verknüpfte Anmeldungen",
        "Melden Sie sich bei Stube mit einem Konto an, das Sie anderswo haben.",
        "Kanidm verknüpfen",
    ] {
        assert!(page.body.contains(text), "{text}: {}", page.body);
    }
    let ask = home
        .round_trip(LINK, "bob", &json!({ "preferred_username": "bob@idm" }))
        .await;
    assert_eq!(ask.status, StatusCode::OK, "{}", ask.body);
    for text in [
        "Kanidm verknüpfen?",
        "kann sich dann bei Stube als",
        "Abbrechen",
    ] {
        assert!(ask.body.contains(text), "{text}: {}", ask.body);
    }
    let linked = submit(&mut home.browser, LINK, &ask, &["csrf", "identity"]).await;
    assert_eq!(
        linked.location.as_deref(),
        Some(SECURITY),
        "{}",
        linked.body
    );
    let page = home.browser.get(SECURITY).await;
    for text in ["Verknüpft am ", "Verknüpfung mit Kanidm aufheben"] {
        assert!(page.body.contains(text), "{text}: {}", page.body);
    }
}
