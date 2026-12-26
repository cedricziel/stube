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
use stube_identity::invitations::Invitations;
use stube_sdk::{AccountId, HouseholdId, Role};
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
async fn visitor_creates_account_joins_and_continues_to_security() {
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

    let (status, headers, html) =
        send(&pages, post(&path, "username=nina&display_name=Nina", None)).await;
    assert_eq!(status, StatusCode::SEE_OTHER, "{html}");
    assert_eq!(headers[header::LOCATION], "/account/security");
    let cookie = headers[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.starts_with(SESSION_COOKIE), "{cookie}");
    let nina = account_named(&f, "nina").await.unwrap();
    assert_eq!(role_of(&f, home, nina).await.as_deref(), Some("member"));

    // A new account has nothing to recover: it is told to finish now.
    let session = cookie.split(';').next().unwrap().to_owned();
    let (status, _, html) = send(&pages, get("/account/security", Some(&session))).await;
    assert_eq!(status, StatusCode::OK, "{html}");
    assert!(
        html.contains("Until you have one of them, you cannot sign in again."),
        "{html}"
    );
    assert!(!html.contains("to recover this account"), "{html}");
    assert!(!html.contains("Open Stube"), "{html}");

    // Used up: the link now shows the generic page.
    let (status, _, _) = send(&pages, get(&path, None)).await;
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
    let (status, _, html) = send(
        &pages,
        post(&path, "username=olga&display_name=Another+Olga", None),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{html}");
    assert!(html.contains("That username is taken"), "{html}");
    assert!(html.contains("value=\"Another Olga\""), "{html}");
    // The link still works.
    let (status, _, _) = send(&pages, post(&path, "username=nina&display_name=Nina", None)).await;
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
