//! `/invite/{token}`: the server-rendered invitation page.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "helpers fail the test by panicking"
)]

pub mod common;

use axum::body::Body;
use http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use stube_identity::authn::session::{NewSession, SESSION_COOKIE};
use stube_identity::authn::totp::TotpSecret;
use stube_identity::clock::Clock;
use stube_identity::invitations::Invitations;
use stube_sdk::{AccountId, HouseholdId, Role};
use tower::ServiceExt;

use common::Fixture;
use common::authenticator::SoftKey;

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

fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
    let mut builder = request(Method::GET, uri);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    builder.body(Body::empty()).unwrap()
}

fn post(uri: &str, form: &str, cookie: Option<&str>) -> Request<Body> {
    let mut builder = request(Method::POST, uri)
        .header(header::ORIGIN, "https://home.example")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    builder.body(Body::from(form.to_owned())).unwrap()
}

async fn send(
    pages: &axum::Router,
    request: Request<Body>,
) -> (StatusCode, http::HeaderMap, String) {
    let response = pages.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
}

fn invitations(f: &Fixture) -> Invitations {
    Invitations::new(
        f.db().clone(),
        "https://home.example".parse().unwrap(),
        f.clock.clone(),
    )
}

const PASSWORD: &str = "correct horse battery staple";

/// The value between `before` and the next `after`.
fn between<'a>(html: &'a str, before: &str, after: char) -> &'a str {
    let start = html.find(before).expect(before) + before.len();
    html[start..].split(after).next().unwrap()
}

/// The form a visitor of `path` fills in with a password and the code of the shown key,
/// and that key.
async fn password_form(
    f: &Fixture,
    pages: &axum::Router,
    path: &str,
    username: &str,
    display_name: &str,
) -> (String, TotpSecret) {
    let (status, _, html) = send(pages, get(path, None)).await;
    assert_eq!(status, StatusCode::OK, "{html}");
    let secret = TotpSecret::from_base32(between(&html, "id=\"totp-secret\">", '<')).unwrap();
    let code = secret.code_at(f.clock.now_unix());
    let enrolment = between(&html, "name=\"enrolment\" value=\"", '"');
    let form = format!(
        "username={username}&display_name={display_name}&password={}&code={code}&enrolment={enrolment}",
        PASSWORD.replace(' ', "+")
    );
    (form, secret)
}

fn post_json(uri: &str, body: &serde_json::Value) -> Request<Body> {
    request(Method::POST, uri)
        .header(header::ORIGIN, "https://home.example")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// A household "Home" with an owner and a link for `role`, as its path.
async fn invitation(f: &Fixture, role: Role, max_uses: i32) -> (HouseholdId, String) {
    let home = f.household("Home").await;
    let owner = f.account("olga").await;
    f.member(home, owner, "owner").await;
    let created = invitations(f)
        .create(home, owner, role, 7, max_uses)
        .await
        .unwrap();
    let path = created.url.strip_prefix("https://home.example").unwrap();
    (home, path.to_owned())
}

async fn role_of(f: &Fixture, household: HouseholdId, account: AccountId) -> Option<String> {
    let mut tx = f.db().instance_tx().await.unwrap();
    let role = sqlx::query_scalar(
        "SELECT role FROM core.memberships WHERE household_id = $1 AND account_id = $2",
    )
    .bind(household)
    .bind(account)
    .fetch_optional(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    role
}

async fn account_named(f: &Fixture, username: &str) -> Option<AccountId> {
    stube_identity::accounts::Accounts::new(f.db().clone())
        .id_by_username(username)
        .await
        .unwrap()
}

/// The `csrf` value of the page's form.
fn csrf(html: &str) -> String {
    let start = html.find("name=\"csrf\" value=\"").expect("csrf field") + 19;
    html[start..].split('"').next().unwrap().to_owned()
}

#[tokio::test]
async fn visitor_adds_a_password_and_joins_at_once() {
    let f = Fixture::new().await;
    let pages = f.pages();
    let (home, path) = invitation(&f, Role::Member, 1).await;

    let (status, headers, html) = send(&pages, get(&path, None)).await;
    assert_eq!(status, StatusCode::OK, "{html}");
    assert!(html.contains("Join Home"), "{html}");
    assert!(html.contains("as a member"), "{html}");
    assert!(
        headers[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap()
            .contains("frame-ancestors 'none'")
    );
    // Signing in first comes back here.
    assert!(html.contains("/login?next=%2Finvite%2F"), "{html}");

    let (form, _) = password_form(&f, &pages, &path, "nina", "Nina").await;
    let (status, headers, html) = send(&pages, post(&path, &form, None)).await;
    assert_eq!(status, StatusCode::SEE_OTHER, "{html}");
    assert_eq!(
        headers[header::LOCATION],
        "/account/security/recovery-codes/offer"
    );
    let cookie = headers[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.starts_with(SESSION_COOKIE), "{cookie}");
    let nina = account_named(&f, "nina").await.unwrap();
    assert_eq!(role_of(&f, home, nina).await.as_deref(), Some("member"));

    let session = cookie.split(';').next().unwrap().to_owned();
    let (status, _, html) = send(&pages, get("/account/security", Some(&session))).await;
    assert_eq!(status, StatusCode::OK, "{html}");
    assert!(html.contains("href=\"/\">Open Stube</a>"), "{html}");

    // Used up: the link now shows the generic page.
    let (status, _, _) = send(&pages, get(&path, None)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn leaving_the_page_or_a_wrong_code_keeps_the_invitation_and_the_name() {
    let f = Fixture::new().await;
    let pages = f.pages();
    let (home, path) = invitation(&f, Role::Member, 1).await;

    // Only a name, as when the page is closed before a sign-in method.
    let (status, headers, html) =
        send(&pages, post(&path, "username=nina&display_name=Nina", None)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{html}");
    assert!(!headers.contains_key(header::SET_COOKIE));
    // A page opened before an update posts no key, and is told so.
    assert!(
        html.contains("has been reloaded. Nothing was saved."),
        "{html}"
    );
    let (form, secret) = password_form(&f, &pages, &path, "nina", "Nina").await;
    let now = f.clock.now_unix();
    let right = secret.code_at(now);
    // Counted up from the right code until no step in the accepted window matches.
    let guess = (1..10)
        .map(|n| format!("{:06}", (right.parse::<u32>().unwrap() + n) % 1_000_000))
        .find(|code| secret.verify(code, now, 0).is_none())
        .unwrap();
    let wrong = form.replace(&format!("&code={right}&"), &format!("&code={guess}&"));
    let (status, _, html) = send(&pages, post(&path, &wrong, None)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{html}");
    // The same key stays, so the authenticator need not be set up again.
    assert!(form.ends_with(between(&html, "name=\"enrolment\" value=\"", '"')));
    assert_eq!(account_named(&f, "nina").await, None);

    let (status, _, html) = send(&pages, post(&path, &form, None)).await;
    assert_eq!(status, StatusCode::SEE_OTHER, "{html}");
    let nina = account_named(&f, "nina").await.unwrap();
    assert_eq!(role_of(&f, home, nina).await.as_deref(), Some("member"));
}

#[tokio::test]
async fn visitor_adds_a_passkey_and_joins_at_once() {
    let f = Fixture::new().await;
    let pages = f.pages();
    let (home, path) = invitation(&f, Role::Member, 1).await;
    let (_, _, html) = send(&pages, get(&path, None)).await;
    assert!(html.contains("id=\"invite-passkey\""), "{html}");
    let start = format!("{path}/passkey/start");

    let taken = serde_json::json!({ "username": "olga", "display_name": "Olga" });
    let (status, _, body) = send(&pages, post_json(&start, &taken)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    let who = serde_json::json!({ "username": "nina", "display_name": "Nina" });
    let (status, _, body) = send(&pages, post_json(&start, &who)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let started: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(account_named(&f, "nina").await, None);

    let options = serde_json::from_value(started["options"].clone()).unwrap();
    let (_, credential) = SoftKey::register(5, &options);
    let done = serde_json::json!({ "ceremony": started["ceremony"], "credential": credential });
    let (status, headers, body) =
        send(&pages, post_json(&format!("{path}/passkey/finish"), &done)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body.contains("/account/security/recovery-codes/offer"),
        "{body}"
    );
    assert!(headers.contains_key(header::SET_COOKIE));
    let nina = account_named(&f, "nina").await.unwrap();
    assert_eq!(role_of(&f, home, nina).await.as_deref(), Some("member"));

    let (status, _, _) = send(&pages, post_json(&start, &who)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn signed_in_account_confirms_with_csrf() {
    let f = Fixture::new().await;
    let pages = f.pages();
    let (home, path) = invitation(&f, Role::Guest, 2).await;
    let ada = f.account("ada").await;
    let (token, _) = f
        .sessions()
        .create(NewSession {
            account: ada,
            restricted: false,
            amr: Vec::new(),
            auth_time: f.now(),
            ip: None,
            user_agent: None,
        })
        .await
        .unwrap();
    let cookie = format!("{SESSION_COOKIE}={}", token.expose());

    let (status, _, html) = send(&pages, get(&path, Some(&cookie))).await;
    assert_eq!(status, StatusCode::OK, "{html}");
    assert!(!html.contains("Create an account"), "{html}");
    let csrf = csrf(&html);

    let (status, _, _) = send(&pages, post(&path, "csrf=forged", Some(&cookie))).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(role_of(&f, home, ada).await, None);

    let form = format!("csrf={csrf}");
    let (status, _, html) = send(&pages, post(&path, &form, Some(&cookie))).await;
    assert_eq!(status, StatusCode::OK, "{html}");
    assert_eq!(role_of(&f, home, ada).await.as_deref(), Some("guest"));
    assert!(html.contains("href=\"/\">Open Stube</a>"), "{html}");
    let (_, _, html) = send(&pages, get("/account/security", Some(&cookie))).await;
    assert!(html.contains("href=\"/\">Open Stube</a>"), "{html}");
    let (status, _, _) = send(&pages, post(&path, &form, Some(&cookie))).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn invalid_links_show_one_page() {
    let f = Fixture::new().await;
    let pages = f.pages();
    let (_, path) = invitation(&f, Role::Member, 1).await;
    let revoked = {
        let (home, other) = (f.household("Other").await, f.account("oleg").await);
        f.member(home, other, "owner").await;
        let created = invitations(&f)
            .create(home, other, Role::Member, 1, 1)
            .await
            .unwrap();
        invitations(&f)
            .revoke(home, created.invitation.id)
            .await
            .unwrap();
        created
            .url
            .strip_prefix("https://home.example")
            .unwrap()
            .to_owned()
    };
    f.clock.advance(time::Duration::days(8));

    let mut pages_seen = Vec::new();
    for path in [
        path.as_str(),
        revoked.as_str(),
        "/invite/AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        "/invite/nonsense",
    ] {
        let (status, _, html) = send(&pages, get(path, None)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        pages_seen.push(html);
        let (status, _, html) =
            send(&pages, post(path, "username=eve&display_name=Eve", None)).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        pages_seen.push(html);
    }
    assert!(pages_seen.windows(2).all(|w| w[0] == w[1]));
    assert_eq!(account_named(&f, "eve").await, None);
}

#[tokio::test]
async fn taken_username_is_409_and_creates_nothing() {
    let f = Fixture::new().await;
    let pages = f.pages();
    let (home, path) = invitation(&f, Role::Member, 1).await;
    let (form, _) = password_form(&f, &pages, &path, "olga", "Another+Olga").await;
    let (status, _, html) = send(&pages, post(&path, &form, None)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{html}");
    assert!(html.contains("That username is taken"), "{html}");
    assert!(html.contains("value=\"Another Olga\""), "{html}");
    // The link still works.
    let (form, _) = password_form(&f, &pages, &path, "nina", "Nina").await;
    let (status, _, _) = send(&pages, post(&path, &form, None)).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let nina = account_named(&f, "nina").await.unwrap();
    assert_eq!(role_of(&f, home, nina).await.as_deref(), Some("member"));
}

#[tokio::test]
async fn twenty_invalid_links_rate_limit_the_ip() {
    let f = Fixture::new().await;
    let pages = f.pages();
    for _ in 0..20 {
        let (status, _, _) = send(&pages, get("/invite/nonsense", None)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    let (status, headers, _) = send(&pages, get("/invite/nonsense", None)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
    assert!(headers.contains_key(header::RETRY_AFTER));
}

#[tokio::test]
async fn guessing_links_by_post_is_rate_limited_too() {
    let f = Fixture::new().await;
    let pages = f.pages();
    let who = serde_json::json!({ "username": "eve", "display_name": "Eve" });
    for attempt in 0..20 {
        let request = match attempt % 2 {
            0 => post("/invite/nonsense", "username=eve", None),
            _ => post_json("/invite/nonsense/passkey/start", &who),
        };
        let (status, _, _) = send(&pages, request).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{attempt}");
    }
    let (status, _, _) = send(&pages, post("/invite/nonsense", "username=eve", None)).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn the_invitation_draws_its_key_as_a_code_to_scan() {
    let f = Fixture::new().await;
    let pages = f.pages();
    let (_, path) = invitation(&f, Role::Member, 1).await;

    for (language, name, copy) in [
        ("en", "QR code for your authenticator app", "Copy key"),
        (
            "de",
            "QR-Code für deine Authenticator-App",
            "Schlüssel kopieren",
        ),
    ] {
        let mut request = get(&path, None);
        request
            .headers_mut()
            .insert(header::ACCEPT_LANGUAGE, language.parse().unwrap());
        let (_, _, html) = send(&pages, request).await;
        let link =
            format!("otpauth:{}", between(&html, "href=\"otpauth:", '"')).replace("&#38;", "&");
        let drawn = html
            .split_once(&format!(r#"role="img" aria-label="{name}">"#))
            .and_then(|(_, rest)| rest.split_once("</div>"))
            .expect("the page draws a QR code")
            .0;
        assert_eq!(common::qr::scan(drawn), link);
        assert!(html.contains(&format!(">{copy}</button>")), "{html}");
    }
}

#[tokio::test]
async fn an_invitation_says_what_happens_next() {
    let f = Fixture::new().await;
    let pages = f.pages();
    let (_, path) = invitation(&f, Role::Member, 1).await;

    let (_, _, html) = send(&pages, get(&path, None)).await;
    assert!(
        html.contains(r#"<p class="intro">You are invited to join Home as a member.</p>"#),
        "{html}"
    );
    // Before the form, so nobody with an account fills it in and gets a second one.
    let have_account = html.find("Already have an account?").expect("sign-in line");
    assert!(have_account > html.find(r#"<p class="intro">"#).unwrap());
    assert!(
        have_account < html.find("What happens next").unwrap(),
        "{html}"
    );
    assert_eq!(html.matches("/login?next=").count(), 1, "{html}");
    let steps = between(&html, r#"<ol class="steps">"#, '\u{0}')
        .split("</ol>")
        .next()
        .unwrap();
    assert!((1..=3).contains(&steps.matches("<li").count()), "{steps}");
    // Without the passkey script only the password way is offered and named.
    for expected in [
        "Set a password with an authenticator app.</li>",
        "<h3 data-passkey-only hidden>Or use a password</h3>",
        r#"<button type="submit" class="primary" data-yields-to-passkey>"#,
    ] {
        assert!(html.contains(expected), "{expected}: {html}");
    }
    assert_eq!(html.matches(r#"class="primary""#).count(), 1, "{html}");
}

fn asking(mut request: Request<Body>, languages: &'static str) -> Request<Body> {
    request.headers_mut().insert(
        header::ACCEPT_LANGUAGE,
        http::HeaderValue::from_static(languages),
    );
    request
}

#[tokio::test]
async fn invitation_is_german_for_a_german_browser() {
    let f = Fixture::new().await;
    let (_, path) = invitation(&f, Role::Member, 1).await;
    let pages = f.pages();
    let german = "de-AT, en;q=0.8";
    let (status, headers, html) = send(&pages, asking(get(&path, None), german)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::VARY], "accept-language");
    for text in [
        "<html lang=\"de\">",
        "<h1>Home beitreten</h1>",
        "Deine Rolle: Mitglied.",
        "Passkey erstellen und beitreten",
        "data-not-added=\"Es wurde kein Passkey hinzugefügt.\"",
    ] {
        assert!(html.contains(text), "{text}: {html}");
    }
    // A form that comes back, a script's answer and a dead link are German too.
    let (form, _) = password_form(&f, &pages, &path, "olga", "Olga").await;
    let (status, _, html) = send(&pages, asking(post(&path, &form, None), german)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(html.contains("Dieser Benutzername ist vergeben."), "{html}");
    let taken = serde_json::json!({ "username": "olga", "display_name": "Olga" });
    let start = post_json(&format!("{path}/passkey/start"), &taken);
    let (_, _, json) = send(&pages, asking(start, german)).await;
    assert!(json.contains("Dieser Benutzername ist vergeben."), "{json}");
    let (status, _, html) = send(&pages, asking(get("/invite/unknown", None), german)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(html.contains("Diese Einladung ist nicht gültig"), "{html}");
}

#[tokio::test]
async fn invitation_stays_english_for_others() {
    let f = Fixture::new().await;
    let (_, path) = invitation(&f, Role::Member, 1).await;
    let pages = f.pages();
    for languages in ["fr", "en-GB, de;q=0.5"] {
        let (_, _, html) = send(&pages, asking(get(&path, None), languages)).await;
        assert!(html.contains("<html lang=\"en\">"), "{html}");
        assert!(html.contains("You are invited to join Home as a member."));
    }
}

#[tokio::test]
async fn recovery_codes_are_offered_and_shown_in_german() {
    let f = Fixture::new().await;
    let (_, path) = invitation(&f, Role::Member, 1).await;
    let pages = f.pages();
    let (form, _) = password_form(&f, &pages, &path, "mara", "Mara").await;
    let (_, headers, _) = send(&pages, post(&path, &form, None)).await;
    let cookie = headers[header::SET_COOKIE].to_str().unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let offer = get("/account/security/recovery-codes/offer", Some(cookie));
    let (_, _, html) = send(&pages, asking(offer, "de")).await;
    assert!(html.contains("<html lang=\"de\">"), "{html}");
    assert!(html.contains("Wiederherstellungscodes sichern"), "{html}");
    let csrf = between(&html, "name=\"csrf\" value=\"", '"');
    let show = post(
        "/account/security/recovery-codes",
        &format!("csrf={csrf}"),
        Some(cookie),
    );
    let (_, _, html) = send(&pages, asking(show, "de")).await;
    assert!(html.contains("Ich habe sie gesichert"), "{html}");
    assert!(html.contains("data-copied=\"Codes kopiert.\""), "{html}");
}
