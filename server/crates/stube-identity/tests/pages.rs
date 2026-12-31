//! The server-rendered sign-in pages: security headers, origin checks and
//! the sign-in flows.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "helpers fail the test by panicking"
)]

pub mod common;

use axum::body::Body;
use http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use tower::ServiceExt;

use common::Fixture;

/// A request from 192.0.2.10, as the server's listener would pass it.
fn request(method: Method, uri: &str) -> http::request::Builder {
    Request::builder()
        .method(method)
        .uri(uri)
        .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [192, 0, 2, 10],
            40000,
        ))))
}

async fn body(response: axum::response::Response) -> String {
    String::from_utf8(
        response
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap()
}

#[tokio::test]
async fn pages_send_csp() {
    let fx = Fixture::new().await;
    let pages = fx.pages();

    for uri in [
        "/login",
        "/login/password",
        "/login/recovery",
        "/static/stube.css",
    ] {
        let response = pages
            .clone()
            .oneshot(request(Method::GET, uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        let headers = response.headers().clone();
        let csp = headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
        for directive in [
            "default-src 'self'",
            "script-src 'self'",
            "style-src 'self'",
            "frame-ancestors 'none'",
            "form-action 'self'",
            "base-uri 'none'",
            "object-src 'none'",
        ] {
            assert!(csp.contains(directive), "{uri}: {csp}");
        }
        assert!(!csp.contains("unsafe"), "{uri}: {csp}");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff", "{uri}");
        // Not `no-referrer`: browsers then send `Origin: null` on form posts,
        // which the origin check refuses.
        assert_eq!(headers[header::REFERRER_POLICY], "same-origin", "{uri}");
        let html = body(response).await;
        if uri.starts_with("/login") {
            assert!(html.starts_with("<!doctype html>"), "{uri}");
            assert!(!html.contains("<script>"), "{uri}: inline script");
            assert!(!html.contains(" style="), "{uri}: inline style");
            for handler in [" onclick=", " onsubmit=", " onload=", "javascript:"] {
                assert!(!html.contains(handler), "{uri}: inline handler");
            }
            assert!(
                html.contains(r#"<link rel="stylesheet" href="/static/stube.css">"#),
                "{uri}"
            );
        }
    }
}

#[tokio::test]
async fn the_pages_bring_their_typeface() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let get = |uri: &str| {
        pages
            .clone()
            .oneshot(request(Method::GET, uri).body(Body::empty()).unwrap())
    };
    let css = body(get("/static/stube.css").await.unwrap()).await;
    let mut declared = 0;
    for file in css.split("url(\"").skip(1) {
        let file = file.split('"').next().unwrap();
        let response = get(&format!("/static/{file}")).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{file}");
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "font/woff2",
            "{file}"
        );
        declared += 1;
    }
    assert_eq!(declared, 3, "next latin, next latin-ext and mono");
    let unknown = get("/static/fonts/other.woff2").await.unwrap();
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn foreign_origin_post_is_403() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let form = "username=alice&password=correct+horse+battery&code=123456";

    for origin in [
        Some("https://evil.example"),
        Some("http://home.example"),
        Some("https://home.example:8443"),
        Some("null"),
        None,
    ] {
        let mut builder = request(Method::POST, "/login/password")
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
        if let Some(origin) = origin {
            builder = builder.header(header::ORIGIN, origin);
        }
        let response = pages
            .clone()
            .oneshot(builder.body(Body::from(form)).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{origin:?}");
        assert!(
            response
                .headers()
                .contains_key(header::CONTENT_SECURITY_POLICY)
        );
    }

    let response = pages
        .oneshot(
            request(Method::POST, "/login/password")
                .header(header::ORIGIN, "https://home.example")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(form))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_ne!(response.status(), StatusCode::FORBIDDEN);
}

const PASSWORD: &str = "correct horse battery";

/// `alice` with password and TOTP; returns the authenticator secret.
async fn alice_with_password(
    fx: &Fixture,
) -> (
    stube_sdk::AccountId,
    stube_identity::authn::totp::TotpSecret,
) {
    use stube_identity::clock::Clock;
    let id = stube_identity::accounts::Accounts::new(fx.db().clone())
        .create(stube_identity::accounts::NewAccount::person(
            "alice", "Alice",
        ))
        .await
        .unwrap()
        .id;
    let secret = stube_identity::authn::totp::TotpSecret::generate().unwrap();
    let code = secret.code_at(fx.clock.now_unix());
    fx.passwords()
        .set(id, PASSWORD, &secret, &code)
        .await
        .unwrap();
    fx.clock.advance_secs(30);
    (id, secret)
}

fn post_form(uri: &str, form: &str) -> Request<Body> {
    request(Method::POST, uri)
        .header(header::ORIGIN, "https://home.example")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(form.to_owned()))
        .unwrap()
}

/// The `name=value` of the session cookie a response sets.
fn session_cookie(response: &axum::response::Response) -> String {
    let set = response.headers()[header::SET_COOKIE].to_str().unwrap();
    set.split(';').next().unwrap().to_owned()
}

fn with_cookie(mut request: Request<Body>, cookie: &str) -> Request<Body> {
    request
        .headers_mut()
        .insert(header::COOKIE, cookie.parse().unwrap());
    request
}

#[tokio::test]
async fn wrong_totp_and_unknown_user_render_same_body() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    alice_with_password(&fx).await;

    let mut answers = Vec::new();
    for form in [
        format!("username=alice&password={PASSWORD}&code=000000"),
        format!("username=nobody&password={PASSWORD}&code=000000"),
        "username=alice&password=wrong+password%21&code=000000".to_owned(),
    ] {
        let response = pages
            .clone()
            .oneshot(post_form("/login/password", &form))
            .await
            .unwrap();
        let status = response.status();
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        answers.push((status, body(response).await));
    }
    assert_eq!(answers[0].0, StatusCode::UNAUTHORIZED);
    assert!(answers[0].1.contains("did not sign you in"));
    assert_eq!(answers[0], answers[1]);
    assert_eq!(answers[0], answers[2]);
}

#[tokio::test]
async fn password_sign_in_sets_session_and_logout_needs_csrf() {
    use stube_identity::clock::Clock;
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let (_, secret) = alice_with_password(&fx).await;
    let code = secret.code_at(fx.clock.now_unix());

    let response = pages
        .clone()
        .oneshot(post_form(
            "/login/password",
            &format!("username=alice&password={PASSWORD}&code={code}"),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()[header::LOCATION], "/");
    let cookie = session_cookie(&response);
    assert!(cookie.starts_with("__Host-stube_session="));

    let page = pages
        .clone()
        .oneshot(with_cookie(
            request(Method::GET, "/account/security")
                .body(Body::empty())
                .unwrap(),
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    let html = body(page).await;
    let csrf = html
        .split(r#"data-form="logout" name="csrf" value=""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap()
        .to_owned();

    let refused = pages
        .clone()
        .oneshot(with_cookie(post_form("/logout", "csrf=forged"), &cookie))
        .await
        .unwrap();
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);

    let out = pages
        .clone()
        .oneshot(with_cookie(
            post_form("/logout", &format!("csrf={csrf}")),
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(out.status(), StatusCode::SEE_OTHER);
    assert!(
        out.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );
    let after = pages
        .oneshot(with_cookie(
            request(Method::GET, "/account/security")
                .body(Body::empty())
                .unwrap(),
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(after.status(), StatusCode::SEE_OTHER);
    assert_eq!(after.headers()[header::LOCATION], "/login");
}

#[tokio::test]
async fn restricted_session_only_reaches_account_security() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let (alice, _) = alice_with_password(&fx).await;
    let codes = fx.recovery_codes().regenerate(alice).await.unwrap();

    let response = pages
        .clone()
        .oneshot(post_form(
            "/login/recovery",
            &format!("username=alice&code={}", codes[0].as_str()),
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()[header::LOCATION], "/account/security");
    let cookie = session_cookie(&response);

    for path in [
        "/login",
        "/login/password",
        "/consent",
        "/oauth/authorize?x=1",
    ] {
        let response = pages
            .clone()
            .oneshot(with_cookie(
                request(Method::GET, path).body(Body::empty()).unwrap(),
                &cookie,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER, "{path}");
        assert_eq!(
            response.headers()[header::LOCATION],
            "/account/security",
            "{path}"
        );
    }
    let page = pages
        .oneshot(with_cookie(
            request(Method::GET, "/account/security")
                .body(Body::empty())
                .unwrap(),
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    assert!(body(page).await.contains("recovery code"));
}

#[tokio::test]
async fn passkey_sign_in_through_pages() {
    use stube_identity::accounts::{Accounts, NewAccount};
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let passkeys = fx.passkeys();
    let alice = Accounts::new(fx.db().clone())
        .create(NewAccount::person("alice", "Alice"))
        .await
        .unwrap()
        .id;
    let (ceremony, options) = passkeys.start_registration(alice).await.unwrap();
    let (mut key, response) = common::authenticator::SoftKey::register(1, &options);
    passkeys
        .finish_registration(alice, ceremony, "Phone", &response)
        .await
        .unwrap();

    let start = pages
        .clone()
        .oneshot(
            request(Method::POST, "/login/passkey/start")
                .header(header::ORIGIN, "https://home.example")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(start.status(), StatusCode::OK);
    let start: serde_json::Value = serde_json::from_str(&body(start).await).unwrap();
    let options = serde_json::from_value(start["options"].clone()).unwrap();
    let assertion = key.assert(&options);
    let finish = serde_json::json!({ "ceremony": start["ceremony"], "credential": assertion });
    let finished = pages
        .oneshot(
            request(Method::POST, "/login/passkey/finish")
                .header(header::ORIGIN, "https://home.example")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(finish.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(finished.status(), StatusCode::OK);
    assert!(session_cookie(&finished).starts_with("__Host-stube_session="));
    assert_eq!(body(finished).await, r#"{"redirect":"/"}"#);
}

#[tokio::test]
async fn throttled_sign_in_page_has_retry_after() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    for _ in 0..5 {
        let form = "username=alice&password=wrong+password%21&code=000000";
        pages
            .clone()
            .oneshot(post_form("/login/password", form))
            .await
            .unwrap();
    }
    let response = pages
        .oneshot(post_form(
            "/login/password",
            "username=alice&password=wrong+password%21&code=000000",
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(response.headers()[header::RETRY_AFTER], "900");
}

#[tokio::test]
async fn missing_client_address_refuses_sign_in() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let response = pages
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/login/password")
                .header(header::ORIGIN, "https://home.example")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("username=a&password=b&code=000000"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test]
async fn new_sign_in_ends_previous_session_and_stale_logout_clears_cookie() {
    use stube_identity::clock::Clock;
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let (_, secret) = alice_with_password(&fx).await;
    let sign_in = |code: String| {
        post_form(
            "/login/password",
            &format!("username=alice&password={PASSWORD}&code={code}"),
        )
    };
    let first = pages
        .clone()
        .oneshot(sign_in(secret.code_at(fx.clock.now_unix())))
        .await
        .unwrap();
    let first = session_cookie(&first);
    fx.clock.advance_secs(30);
    let second = pages
        .clone()
        .oneshot(with_cookie(
            sign_in(secret.code_at(fx.clock.now_unix())),
            &first,
        ))
        .await
        .unwrap();
    assert_eq!(second.status(), StatusCode::SEE_OTHER);

    let old = pages
        .clone()
        .oneshot(with_cookie(
            request(Method::GET, "/account/security")
                .body(Body::empty())
                .unwrap(),
            &first,
        ))
        .await
        .unwrap();
    assert_eq!(
        old.headers()[header::LOCATION],
        "/login",
        "the replaced session ended"
    );

    let stale = pages
        .oneshot(with_cookie(post_form("/logout", "csrf=x"), &first))
        .await
        .unwrap();
    assert_eq!(stale.status(), StatusCode::SEE_OTHER);
    assert!(
        stale.headers()[header::SET_COOKIE]
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );
}

/// The CSRF token for `form` on the account-security page.
async fn security_csrf(pages: &axum::Router, cookie: &str, form: &str) -> String {
    let page = pages
        .clone()
        .oneshot(with_cookie(
            request(Method::GET, "/account/security")
                .body(Body::empty())
                .unwrap(),
            cookie,
        ))
        .await
        .unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    let html = body(page).await;
    let marker = format!(r#"data-form="{form}" name="csrf" value=""#);
    html.split(&marker)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("the page carries the form's CSRF token")
        .to_owned()
}

/// A restricted session for `alice` via a recovery code.
async fn recovery_session(fx: &Fixture, pages: &axum::Router) -> (stube_sdk::AccountId, String) {
    let (alice, _) = alice_with_password(fx).await;
    let codes = fx.recovery_codes().regenerate(alice).await.unwrap();
    let response = pages
        .clone()
        .oneshot(post_form(
            "/login/recovery",
            &format!("username=alice&code={}", codes[0].as_str()),
        ))
        .await
        .unwrap();
    (alice, session_cookie(&response))
}

fn post_json(uri: &str, json: &serde_json::Value, cookie: &str) -> Request<Body> {
    with_cookie(
        request(Method::POST, uri)
            .header(header::ORIGIN, "https://home.example")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json.to_string()))
            .unwrap(),
        cookie,
    )
}

#[tokio::test]
async fn restricted_session_enrolls_passkey_and_upgrades() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let (alice, cookie) = recovery_session(&fx, &pages).await;
    let csrf = security_csrf(&pages, &cookie, "passkey-register").await;

    let start = pages
        .clone()
        .oneshot(post_json(
            "/account/security/passkeys/start",
            &serde_json::json!({ "csrf": csrf }),
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(start.status(), StatusCode::OK);
    let start: serde_json::Value = serde_json::from_str(&body(start).await).unwrap();
    let options = serde_json::from_value(start["options"].clone()).unwrap();
    let (_, credential) = common::authenticator::SoftKey::register(3, &options);
    let finish = pages
        .clone()
        .oneshot(post_json(
            "/account/security/passkeys/finish",
            &serde_json::json!({
                "csrf": csrf,
                "ceremony": start["ceremony"],
                "name": "Laptop",
                "credential": credential,
            }),
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(finish.status(), StatusCode::OK);
    // Recovery codes are left, so no offer to save new ones.
    let finish: serde_json::Value = serde_json::from_str(&body(finish).await).unwrap();
    assert_eq!(finish["redirect"], "/account/security");
    assert_eq!(fx.passkeys().list(alice).await.unwrap()[0].name, "Laptop");

    // The session is full now: other pages no longer send it back.
    let login = pages
        .oneshot(with_cookie(
            request(Method::GET, "/login").body(Body::empty()).unwrap(),
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(login.status(), StatusCode::OK);
}

#[tokio::test]
async fn restricted_session_cannot_delete_passkey() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let passkeys = fx.passkeys();
    let (alice, cookie) = recovery_session(&fx, &pages).await;
    let (ceremony, options) = passkeys.start_registration(alice).await.unwrap();
    let (_, credential) = common::authenticator::SoftKey::register(4, &options);
    let id = passkeys
        .finish_registration(alice, ceremony, "Phone", &credential)
        .await
        .unwrap();
    let csrf = security_csrf(&pages, &cookie, "passkey-delete").await;

    let response = pages
        .clone()
        .oneshot(with_cookie(
            post_form(
                &format!("/account/security/passkeys/{}/delete", id.uuid()),
                &format!("csrf={csrf}"),
            ),
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(passkeys.list(alice).await.unwrap().len(), 1);

    // Nor may it replace the recovery codes.
    let csrf = security_csrf(&pages, &cookie, "recovery-codes").await;
    let response = pages
        .oneshot(with_cookie(
            post_form("/account/security/recovery-codes", &format!("csrf={csrf}")),
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn stale_full_session_reauthenticates() {
    use stube_identity::clock::Clock;
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let (_, secret) = alice_with_password(&fx).await;
    let response = pages
        .clone()
        .oneshot(post_form(
            "/login/password",
            &format!(
                "username=alice&password={PASSWORD}&code={}",
                secret.code_at(fx.clock.now_unix())
            ),
        ))
        .await
        .unwrap();
    let cookie = session_cookie(&response);
    let csrf = security_csrf(&pages, &cookie, "recovery-codes").await;

    fx.clock.advance_secs(30 * 60);
    let response = pages
        .oneshot(with_cookie(
            post_form("/account/security/recovery-codes", &format!("csrf={csrf}")),
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()[header::LOCATION], "/login");
    // The old password still signs in.
    fx.clock.advance_secs(30);
    let code = secret.code_at(fx.clock.now_unix());
    assert!(
        fx.login()
            .password("alice", PASSWORD, &code, "192.0.2.1".parse().unwrap())
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn a_full_session_never_gets_the_authenticator_key() {
    use stube_identity::accounts::{Accounts, NewAccount};
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let passkeys = fx.passkeys();
    let alice = Accounts::new(fx.db().clone())
        .create(NewAccount::person("alice", "Alice"))
        .await
        .unwrap()
        .id;
    let (ceremony, options) = passkeys.start_registration(alice).await.unwrap();
    let (mut key, credential) = common::authenticator::SoftKey::register(5, &options);
    passkeys
        .finish_registration(alice, ceremony, "Phone", &credential)
        .await
        .unwrap();
    // Sign in with the passkey through the pages.
    let start = pages
        .clone()
        .oneshot(post_json(
            "/login/passkey/start",
            &serde_json::json!({}),
            "",
        ))
        .await
        .unwrap();
    let start: serde_json::Value = serde_json::from_str(&body(start).await).unwrap();
    let assertion = key.assert(&serde_json::from_value(start["options"].clone()).unwrap());
    let finished = pages
        .clone()
        .oneshot(post_json(
            "/login/passkey/finish",
            &serde_json::json!({ "ceremony": start["ceremony"], "credential": assertion }),
            "",
        ))
        .await
        .unwrap();
    let cookie = session_cookie(&finished);

    let html = body(get_page(&pages, "/account/security", &cookie).await).await;
    assert_no_key(&html);
    assert!(
        html.contains(r#"href="/app/system:settings/security""#),
        "{html}"
    );
    assert!(!html.contains("Set up authenticator app"), "{html}");

    // Asking the way the button does gets the way to Settings, not a key.
    let csrf = security_csrf(&pages, &cookie, "logout").await;
    let asked = pages
        .clone()
        .oneshot(with_cookie(
            post_form("/account/security/authenticator", &format!("csrf={csrf}")),
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(asked.status(), StatusCode::FORBIDDEN);
    assert_no_key(&body(asked).await);
}

/// No authenticator key in any of the forms a page carries one.
fn assert_no_key(html: &str) {
    for leak in ["totp-secret", "otpauth:", "<svg", r#"name="enrolment""#] {
        assert!(!html.contains(leak), "{leak}: {html}");
    }
}

#[tokio::test]
async fn the_authenticator_key_shows_only_after_the_button() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let cookie = new_account_session(&fx).await;

    let before = body(get_page(&pages, "/account/security", &cookie).await).await;
    assert_no_key(&before);
    assert!(before.contains("Set up authenticator app"), "{before}");
    let forged = pages
        .clone()
        .oneshot(with_cookie(
            post_form("/account/security/authenticator", "csrf=x"),
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(forged.status(), StatusCode::FORBIDDEN);
    assert_no_key(&body(forged).await);

    let asked = ask_for_key(&pages, &cookie).await;
    assert_eq!(asked.status(), StatusCode::OK);
    assert_eq!(asked.headers()[header::CACHE_CONTROL], "no-store");
    let shown = body(asked).await;
    assert!(shown.contains(r#"<code id="totp-secret">"#), "{shown}");
    assert!(shown.contains("otpauth:"), "{shown}");
    // The code holds the same link, and its name says what it is, not the key.
    let link = shown
        .split(r#"href="otpauth:"#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .map(|rest| format!("otpauth:{rest}").replace("&#38;", "&"))
        .expect("the page links to the authenticator app");
    let drawn = shown
        .split(r#"role="img" aria-label="QR code for your authenticator app">"#)
        .nth(1)
        .and_then(|rest| rest.split("</div>").next())
        .expect("the page draws a QR code");
    assert_eq!(common::qr::scan(drawn), link);
    assert!(shown.contains(">Copy key</button>"), "{shown}");

    // Leaving the page and coming back shows none again.
    assert_no_key(&body(get_page(&pages, "/account/security", &cookie).await).await);
}

/// Presses "Set up authenticator app".
async fn ask_for_key(pages: &axum::Router, cookies: &str) -> axum::response::Response {
    let csrf = security_csrf(pages, cookies, "authenticator").await;
    pages
        .clone()
        .oneshot(with_cookie(
            post_form("/account/security/authenticator", &format!("csrf={csrf}")),
            cookies,
        ))
        .await
        .unwrap()
}

#[tokio::test]
async fn stale_restricted_session_cannot_enrol() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let (_, cookie) = recovery_session(&fx, &pages).await;
    let csrf = security_csrf(&pages, &cookie, "passkey-register").await;
    fx.clock.advance_secs(11 * 60);

    let response = pages
        .oneshot(post_json(
            "/account/security/passkeys/start",
            &serde_json::json!({ "csrf": csrf }),
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body: serde_json::Value = serde_json::from_str(&body(response).await).unwrap();
    assert_eq!(body["redirect"], "/login");
}

const OFFER: &str = "/account/security/recovery-codes/offer";

async fn get_page(pages: &axum::Router, uri: &str, cookie: &str) -> axum::response::Response {
    pages
        .clone()
        .oneshot(with_cookie(
            request(Method::GET, uri).body(Body::empty()).unwrap(),
            cookie,
        ))
        .await
        .unwrap()
}

/// `bob`, new and signed in as after `/setup` or an invitation: restricted,
/// with no sign-in method yet.
async fn new_account_session(fx: &Fixture) -> String {
    use stube_identity::clock::Clock;
    let bob = stube_identity::accounts::Accounts::new(fx.db().clone())
        .create(stube_identity::accounts::NewAccount::person("bob", "Bob"))
        .await
        .unwrap()
        .id;
    let (token, _) = fx
        .sessions()
        .create(stube_identity::authn::session::NewSession {
            account: bob,
            restricted: true,
            amr: Vec::new(),
            auth_time: fx.clock.now(),
            ip: None,
            user_agent: None,
        })
        .await
        .unwrap();
    format!("__Host-stube_session={}", token.expose())
}

/// Sets the password the security page proposes, from a session with `cookies`.
async fn set_first_password(
    fx: &Fixture,
    pages: &axum::Router,
    cookies: &str,
) -> axum::response::Response {
    use stube_identity::clock::Clock;
    let html = body(ask_for_key(pages, cookies).await).await;
    let between = |start: &str, end: char| {
        html.split(start)
            .nth(1)
            .and_then(|rest| rest.split(end).next())
            .unwrap()
            .to_owned()
    };
    let csrf = between(r#"data-form="password" name="csrf" value=""#, '"');
    let enrolment = between(r#"name="enrolment" value=""#, '"');
    let secret = stube_identity::authn::totp::TotpSecret::from_base32(&between(
        r#"<code id="totp-secret">"#,
        '<',
    ))
    .unwrap();
    let code = secret.code_at(fx.clock.now_unix());
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("csrf", &csrf)
        .append_pair("enrolment", &enrolment)
        .append_pair("password", PASSWORD)
        .append_pair("code", &code)
        .finish();
    pages
        .clone()
        .oneshot(with_cookie(
            post_form("/account/security/password", &form),
            cookies,
        ))
        .await
        .unwrap()
}

#[tokio::test]
async fn a_first_sign_in_method_leads_to_saving_recovery_codes() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let cookie = new_account_session(&fx).await;

    let saved = set_first_password(&fx, &pages, &cookie).await;
    assert_eq!(saved.status(), StatusCode::SEE_OTHER);
    assert_eq!(saved.headers()[header::LOCATION], OFFER);

    // The offer creates nothing and leads on to Stube; "Later" leaves a reminder on the security page.
    let offer = get_page(&pages, OFFER, &cookie).await;
    assert_eq!(offer.status(), StatusCode::OK);
    let offer = body(offer).await;
    assert!(offer.contains("Show recovery codes"), "{offer}");
    assert!(offer.contains(r#"<p class="intro">"#), "{offer}");
    assert!(offer.contains(r#"<p class="alternatives">"#), "{offer}");
    assert!(offer.contains(r#"href="/">Later<"#), "{offer}");
    let security = body(get_page(&pages, "/account/security", &cookie).await).await;
    assert!(
        security.contains("You have no recovery codes"),
        "{security}"
    );

    let csrf = security_csrf(&pages, &cookie, "recovery-codes").await;
    assert!(offer.contains(r#"name="offered" value="true""#), "{offer}");
    let shown = pages
        .clone()
        .oneshot(with_cookie(
            post_form(
                "/account/security/recovery-codes",
                &format!("csrf={csrf}&offered=true"),
            ),
            &cookie,
        ))
        .await
        .unwrap();
    assert_eq!(shown.status(), StatusCode::OK);
    let shown = body(shown).await;
    for expected in [
        r#"download="stube-recovery-codes.txt""#,
        "Copy codes",
        r#"href="/">I saved them<"#,
    ] {
        assert!(shown.contains(expected), "{expected}: {shown}");
    }
    assert!(shown.contains(r#"<p class="intro">"#), "{shown}");
    // Buttons of the card itself, so they are as wide as the others.
    assert!(!shown.contains(r#"<p><a class="button"#), "{shown}");
    // There were no codes before, so none stopped working.
    assert!(!shown.contains("old codes"), "{shown}");

    let security = body(get_page(&pages, "/account/security", &cookie).await).await;
    assert!(!security.contains("You have no recovery codes"));
    assert!(security.contains(r#"<p class="intro">"#), "{security}");
    // "Open Stube" leads; saving a password is one of the settings below it.
    assert_eq!(security.matches(r#"class="button primary""#).count(), 1);
    assert_eq!(
        security.matches(r#"class="primary""#).count(),
        0,
        "{security}"
    );
    let again = get_page(&pages, OFFER, &cookie).await;
    assert_eq!(again.headers()[header::LOCATION], "/");

    // Somebody who asks for new codes on the security page goes back to it.
    let csrf = security_csrf(&pages, &cookie, "recovery-codes").await;
    let replaced = pages
        .clone()
        .oneshot(with_cookie(
            post_form("/account/security/recovery-codes", &format!("csrf={csrf}")),
            &cookie,
        ))
        .await
        .unwrap();
    let replaced = body(replaced).await;
    assert!(
        replaced.contains("your old codes no longer work"),
        "{replaced}"
    );
    assert!(
        replaced.contains(r#"href="/account/security">I saved them<"#),
        "{replaced}"
    );
}

/// The sign-in pages that also serve `/oauth/authorize`.
fn app_pages(fx: &Fixture) -> axum::Router {
    fx.authorize_pages(
        std::sync::Arc::new(common::oauth::NoDocuments),
        common::oauth::ISSUER,
    )
}

/// Where an app's sign-in request sends a person who is signed out: the request
/// with its sign-in marker.
async fn app_request(fx: &Fixture) -> String {
    use common::oauth::{Browser, CHALLENGE, TOOL, TOOL_REDIRECT};
    common::oauth::dynamic_client(fx).await;
    let answer = Browser::new(fx)
        .authorize(&[
            ("response_type", "code"),
            ("client_id", TOOL),
            ("redirect_uri", TOOL_REDIRECT),
            ("code_challenge", CHALLENGE),
            ("code_challenge_method", "S256"),
            ("state", "a&b"),
        ])
        .await;
    let next = answer.param("next").unwrap();
    assert!(next.contains("stube_login="), "{next}");
    next
}

/// Signs alice in with a recovery code, from the form that carries `next`.
async fn recovery_sign_in(
    pages: &axum::Router,
    code: &str,
    next: &str,
) -> axum::response::Response {
    let form = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("username", "alice")
        .append_pair("code", code)
        .append_pair("next", next)
        .finish();
    pages
        .clone()
        .oneshot(post_form("/login/recovery", &form))
        .await
        .unwrap()
}

/// What the browser holds after `response`: a cleared cookie is dropped.
fn held_cookies(response: &axum::response::Response) -> String {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|value| value.to_str().unwrap().split(';').next().unwrap())
        .filter(|pair| !pair.ends_with('='))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Whether `response` tells the browser to forget the remembered place.
fn forgets_the_place(response: &axum::response::Response) -> bool {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .any(|value| {
            let value = value.to_str().unwrap();
            value.starts_with("__Host-stube_resume=;") && value.ends_with("Max-Age=0")
        })
}

#[tokio::test]
async fn a_recovery_code_sign_in_returns_to_the_app_that_asked() {
    let fx = Fixture::new().await;
    let pages = app_pages(&fx);
    let (alice, _) = alice_with_password(&fx).await;
    let codes = fx.recovery_codes().regenerate(alice).await.unwrap();
    let next = app_request(&fx).await;

    let signed_in = recovery_sign_in(&pages, codes[0].as_str(), &next).await;
    let cookies = held_cookies(&signed_in);

    // Codes are left, so there is no offer: straight back to the app.
    let saved = set_first_password(&fx, &pages, &cookies).await;
    assert_eq!(saved.status(), StatusCode::SEE_OTHER);
    assert_eq!(saved.headers()[header::LOCATION], next);
}

#[tokio::test]
async fn later_returns_to_the_app_after_the_last_recovery_code() {
    let fx = Fixture::new().await;
    let pages = app_pages(&fx);
    let (alice, _) = alice_with_password(&fx).await;
    let codes = fx.recovery_codes().regenerate(alice).await.unwrap();
    for code in &codes[1..] {
        fx.login()
            .recovery("alice", code.as_str(), [192, 0, 2, 11].into())
            .await
            .unwrap();
    }
    let next = app_request(&fx).await;

    let signed_in = recovery_sign_in(&pages, codes[0].as_str(), &next).await;
    let cookies = held_cookies(&signed_in);
    let saved = set_first_password(&fx, &pages, &cookies).await;
    assert_eq!(saved.headers()[header::LOCATION], OFFER);
    let offer = body(get_page(&pages, OFFER, &cookies).await).await;
    let link = format!(r#"href="{}">Later<"#, next.replace('&', "&#38;"));
    assert!(offer.contains(&link), "{link}: {offer}");
}

#[tokio::test]
async fn only_a_marked_app_request_is_remembered() {
    let fx = Fixture::new().await;
    let pages = app_pages(&fx);
    let (alice, _) = alice_with_password(&fx).await;
    let codes = fx.recovery_codes().regenerate(alice).await.unwrap();
    let marked = app_request(&fx).await;
    let unmarked = marked.split("&stube_login=").next().unwrap().to_owned();
    let tampered = marked.replace("state=a%26b", "state=other");
    assert_ne!(tampered, marked);

    for (code, next) in codes.iter().zip([unmarked, tampered]) {
        let signed_in = recovery_sign_in(&pages, code.as_str(), &next).await;
        assert_eq!(signed_in.status(), StatusCode::SEE_OTHER, "{next}");
        assert!(forgets_the_place(&signed_in), "{next}");
        assert!(!held_cookies(&signed_in).contains("stube_resume"), "{next}");
    }
}

#[tokio::test]
async fn a_page_visit_while_held_back_changes_nothing_remembered() {
    let fx = Fixture::new().await;
    let pages = app_pages(&fx);
    let cookie = new_account_session(&fx).await;
    let next = app_request(&fx).await;

    let held = get_page(&pages, &next, &cookie).await;
    assert_eq!(held.headers()[header::LOCATION], "/account/security");
    assert!(!held.headers().contains_key(header::SET_COOKIE));
}

#[tokio::test]
async fn signing_out_and_signing_in_again_forget_the_remembered_place() {
    let fx = Fixture::new().await;
    let pages = app_pages(&fx);
    let (alice, _) = alice_with_password(&fx).await;
    let codes = fx.recovery_codes().regenerate(alice).await.unwrap();

    let again = recovery_sign_in(&pages, codes[0].as_str(), "").await;
    assert!(forgets_the_place(&again));

    let out = pages
        .clone()
        .oneshot(post_form("/logout", "csrf=none"))
        .await
        .unwrap();
    assert!(forgets_the_place(&out));
}

#[tokio::test]
async fn the_recovery_code_page_says_what_to_do_without_a_code() {
    let fx = Fixture::new().await;
    let page = get_page(&fx.pages(), "/login/recovery", "").await;
    assert!(
        body(page)
            .await
            .contains("No code? The person who runs this server can make you a recovery link.")
    );
}

#[tokio::test]
async fn the_sign_in_pages_share_one_frame() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let get = |uri: &str| {
        pages
            .clone()
            .oneshot(request(Method::GET, uri).body(Body::empty()).unwrap())
    };

    for uri in ["/login", "/login/password", "/login/recovery"] {
        let html = body(get(uri).await.unwrap()).await;
        assert!(
            html.contains(r#"<span class="mark" aria-hidden="true"></span>"#),
            "{uri}"
        );
        assert_eq!(html.matches("<h1>").count(), 1, "{uri}");
        assert_eq!(html.matches(r#"<p class="intro""#).count(), 1, "{uri}");
        assert_eq!(html.matches(r#"class="primary""#).count(), 1, "{uri}");
    }

    // Error pages use the same frame.
    let dead = body(get("/invite/not-a-link").await.unwrap()).await;
    assert!(dead.contains(r#"<p class="intro">"#), "{dead}");

    let css = body(get("/static/stube.css").await.unwrap()).await;
    // The house mark travels in the stylesheet: no new route, nothing from outside.
    assert!(css.contains("url(data:image/svg+xml;base64,"));
    // A size in px would ignore the reader's text size.
    assert!(!css.contains("font-size: 16px"));
}

#[tokio::test]
async fn a_browser_without_passkeys_is_not_told_to_use_one() {
    let fx = Fixture::new().await;
    let html = body(
        fx.pages()
            .oneshot(request(Method::GET, "/login").body(Body::empty()).unwrap())
            .await
            .unwrap(),
    )
    .await;

    // What shows before, and without, the passkey script.
    for expected in [
        r#"data-passkey-text="Use your passkey, or continue with your username.">Enter your username to continue.</p>"#,
        r#"<button type="button" id="passkey-sign-in" hidden>"#,
        r#"<button type="submit" class="primary" data-yields-to-passkey>Continue with password</button>"#,
    ] {
        assert!(html.contains(expected), "{expected}: {html}");
    }
}

/// `request` from a browser that prefers German.
fn in_german(mut request: Request<Body>) -> Request<Body> {
    request.headers_mut().insert(
        header::ACCEPT_LANGUAGE,
        http::HeaderValue::from_static("de-DE"),
    );
    request
}

#[tokio::test]
async fn sign_in_is_german_for_a_german_browser() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    for (uri, expected) in [
        ("/login", "Mit Passkey anmelden"),
        (
            "/login",
            "data-not-used=\"Es wurde kein Passkey verwendet.\"",
        ),
        ("/login/password", "<h1>Mit Passwort anmelden</h1>"),
        (
            "/login/recovery",
            "<h1>Wiederherstellungscode verwenden</h1>",
        ),
        ("/recover/unknown", "Dieser Link funktioniert nicht"),
        ("/nothing-here", "Diese Seite gibt es nicht."),
    ] {
        let get = request(Method::GET, uri).body(Body::empty()).unwrap();
        let html = body(pages.clone().oneshot(in_german(get)).await.unwrap()).await;
        assert!(html.contains("<html lang=\"de\">"), "{uri}: {html}");
        assert!(html.contains(expected), "{uri}: {html}");
    }

    let wrong = post_form("/login/password", "username=x&password=y&code=000000");
    let refused = pages.clone().oneshot(in_german(wrong)).await.unwrap();
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    let html = body(refused).await;
    assert!(
        html.contains("Mit diesen Angaben hat das Anmelden nicht geklappt."),
        "{html}"
    );
}

#[tokio::test]
async fn account_security_is_german_for_a_german_browser() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    let (alice, _) = alice_with_password(&fx).await;
    let codes = fx.recovery_codes().regenerate(alice).await.unwrap();

    // Signed in with a recovery code: only adding a sign-in method is open.
    let response = pages
        .clone()
        .oneshot(post_form(
            "/login/recovery",
            &format!("username=alice&code={}", codes[0].as_str()),
        ))
        .await
        .unwrap();
    let cookie = session_cookie(&response);
    let show = |request| {
        let pages = pages.clone();
        let request = in_german(with_cookie(request, &cookie));
        async move {
            let response = pages.oneshot(request).await.unwrap();
            (response.status(), body(response).await)
        }
    };
    let (status, html) = show(
        request(Method::GET, "/account/security")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for text in [
        "<html lang=\"de\">",
        "<h1>Kontosicherheit</h1>",
        "Du hast dich angemeldet, um dieses Konto wiederherzustellen.",
        "Noch keine Passkeys.",
        "Passwort ändern",
        "Authenticator-App einrichten",
        "Wiederherstellungscodes",
        "Abmelden",
        "data-not-added=\"Es wurde kein Passkey hinzugefügt.\"",
    ] {
        assert!(html.contains(text), "{text}: {html}");
    }
    for english in [
        "Account security",
        "Sign out",
        "Recovery codes",
        "Passkeys yet",
    ] {
        assert!(!html.contains(english), "{english}: {html}");
    }

    // The key, and a refused change, are German too.
    let (status, key) = show(post_form(
        "/account/security/authenticator",
        &format!(
            "csrf={}",
            security_csrf(&pages, &cookie, "authenticator").await
        ),
    ))
    .await;
    assert_eq!(status, StatusCode::OK);
    for text in [
        "Schlüssel kopieren",
        "Neues Passwort (12 bis 128 Zeichen)",
        "data-copied=\"Schlüssel kopiert.\"",
    ] {
        assert!(key.contains(text), "{text}: {key}");
    }
    let (status, refused) = show(post_form("/logout", "csrf=forged")).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(refused.contains("Anfrage abgelehnt"), "{refused}");
    assert!(refused.contains("<html lang=\"de\">"), "{refused}");
    let (status, refused) = show(post_form(
        "/account/security/recovery-codes",
        &format!(
            "csrf={}",
            security_csrf(&pages, &cookie, "recovery-codes").await
        ),
    ))
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(
        refused.contains("Erst einen Weg zum Anmelden hinzufügen"),
        "{refused}"
    );
}
