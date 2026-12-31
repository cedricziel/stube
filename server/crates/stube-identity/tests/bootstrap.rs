//! First-run bootstrap: a one-time setup token while no instance admin
//! exists, and `/setup`, which creates the first admin and household once.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::os::unix::fs::PermissionsExt;

use axum::body::Body;
use http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use stube_sdk::Role;
use tower::ServiceExt;

use common::Fixture;

fn request(method: Method, uri: &str) -> http::request::Builder {
    Request::builder()
        .method(method)
        .uri(uri)
        .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
            [192, 0, 2, 20],
            40000,
        ))))
}

fn setup_post(token: &str, username: &str) -> Request<Body> {
    request(Method::POST, "/setup")
        .header(header::ORIGIN, "https://home.example")
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
        .body(Body::from(format!(
            "token={token}&username={username}&display_name=Root&household=Home"
        )))
        .unwrap()
}

async fn get(pages: &axum::Router, uri: &str) -> StatusCode {
    pages
        .clone()
        .oneshot(request(Method::GET, uri).body(Body::empty()).unwrap())
        .await
        .unwrap()
        .status()
}

async fn count(fx: &Fixture, sql: &str) -> i64 {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let n = sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    n
}

#[tokio::test]
async fn empty_database_writes_setup_token() {
    let fx = Fixture::new().await;
    let bootstrap = fx.bootstrap();

    let url = bootstrap.prepare().await.unwrap().unwrap();
    let file = fx.data_dir.path().join("setup-token");
    let token = std::fs::read_to_string(&file).unwrap();
    assert_eq!(
        url,
        format!("https://home.example/setup?token={}", token.trim())
    );
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        count(
            &fx,
            "SELECT count(*) FROM core.one_time_links WHERE kind = 'setup'"
        )
        .await,
        1
    );

    // A restart replaces the token; the old one stops working.
    let again = bootstrap.prepare().await.unwrap().unwrap();
    assert_ne!(again, url);
    assert!(!bootstrap.check(token.trim()).await.unwrap());
    let new_token = std::fs::read_to_string(&file).unwrap();
    assert!(bootstrap.check(new_token.trim()).await.unwrap());
    assert_eq!(
        count(
            &fx,
            "SELECT count(*) FROM core.one_time_links WHERE kind = 'setup'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn setup_creates_admin_and_household_once() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    fx.bootstrap().prepare().await.unwrap();
    let file = fx.data_dir.path().join("setup-token");
    let token = std::fs::read_to_string(&file).unwrap().trim().to_owned();

    let form = pages
        .clone()
        .oneshot(
            request(Method::GET, &format!("/setup?token={token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(form.status(), StatusCode::OK);
    let form = form.into_body().collect().await.unwrap().to_bytes();
    let form = std::str::from_utf8(&form).unwrap();
    assert!(
        form.contains(r#"<p class="intro">Create the first account for this Stube.</p>"#),
        "{form}"
    );
    let response = pages
        .clone()
        .oneshot(setup_post(&token, "root"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()[header::LOCATION], "/account/security");
    let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(cookie.starts_with("__Host-stube_session="));

    let accounts = stube_identity::accounts::Accounts::new(fx.db().clone());
    let root = accounts.id_by_username("root").await.unwrap().unwrap();
    assert!(accounts.get(root).await.unwrap().unwrap().instance_admin);
    let household: uuid::Uuid = {
        let mut tx = fx.db().instance_tx().await.unwrap();
        let id =
            sqlx::query_scalar("SELECT household_id FROM core.memberships WHERE account_id = $1")
                .bind(root)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        tx.commit().await.unwrap();
        id
    };
    let household = stube_sdk::HouseholdId::from_uuid(household).unwrap();
    assert_eq!(
        accounts.role(household, root).await.unwrap(),
        Some(Role::Owner)
    );
    assert!(!file.exists(), "the token file is deleted");

    // Setup is done: the page and the form are gone.
    assert_eq!(
        get(&pages, &format!("/setup?token={token}")).await,
        StatusCode::NOT_FOUND
    );
    // The used token is told it was used; any other token is not found.
    let again = pages
        .clone()
        .oneshot(setup_post(&token, "second"))
        .await
        .unwrap();
    assert_eq!(again.status(), StatusCode::CONFLICT);
    let other = pages
        .clone()
        .oneshot(setup_post("garbage", "second"))
        .await
        .unwrap();
    assert_eq!(other.status(), StatusCode::NOT_FOUND);
    assert_eq!(count(&fx, "SELECT count(*) FROM core.accounts").await, 1);
}

#[tokio::test]
async fn lost_setup_session_resumes_instead_of_locking_out() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    fx.bootstrap().prepare().await.unwrap();
    let file = fx.data_dir.path().join("setup-token");
    let token = std::fs::read_to_string(&file).unwrap().trim().to_owned();
    let response = pages
        .clone()
        .oneshot(setup_post(&token, "root"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    let root = stube_identity::accounts::Accounts::new(fx.db().clone())
        .id_by_username("root")
        .await
        .unwrap()
        .unwrap();

    // The browser lost its session before enrolling: a restart issues a
    // new token, which resumes with the same admin.
    let url = fx.bootstrap().prepare().await.unwrap().unwrap();
    let token = url.split("token=").nth(1).unwrap().to_owned();
    assert_eq!(
        get(&pages, &format!("/setup?token={token}")).await,
        StatusCode::OK
    );
    let response = pages
        .clone()
        .oneshot(setup_post(&token, "ignored"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(count(&fx, "SELECT count(*) FROM core.accounts").await, 1);
    assert_eq!(count(&fx, "SELECT count(*) FROM core.households").await, 1);

    // Once the admin has a sign-in method, setup is done for good, and the
    // record of who completed it stays.
    let secret = stube_identity::authn::totp::TotpSecret::generate().unwrap();
    let code = secret.code_at(stube_identity::clock::Clock::now_unix(&*fx.clock));
    fx.passwords()
        .set(root, "correct horse battery", &secret, &code)
        .await
        .unwrap();
    assert_eq!(fx.bootstrap().prepare().await.unwrap(), None);
    assert!(!file.exists());
    assert_eq!(
        count(
            &fx,
            "SELECT count(*) FROM core.one_time_links WHERE used_at IS NOT NULL"
        )
        .await,
        2
    );
}

#[tokio::test]
async fn concurrent_setup_creates_one_account() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    fx.bootstrap().prepare().await.unwrap();
    let token = std::fs::read_to_string(fx.data_dir.path().join("setup-token"))
        .unwrap()
        .trim()
        .to_owned();

    let (a, b) = tokio::join!(
        pages.clone().oneshot(setup_post(&token, "first")),
        pages.clone().oneshot(setup_post(&token, "second")),
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    let created = [&a, &b]
        .iter()
        .filter(|r| r.status() == StatusCode::SEE_OTHER)
        .count();
    assert_eq!(created, 1, "{} {}", a.status(), b.status());
    let other = if a.status() == StatusCode::SEE_OTHER {
        b
    } else {
        a
    };
    assert_eq!(other.status(), StatusCode::CONFLICT);
    let html = String::from_utf8(
        other
            .into_body()
            .collect()
            .await
            .unwrap()
            .to_bytes()
            .to_vec(),
    )
    .unwrap();
    assert!(html.contains("Setup is already done"), "{html}");
    assert_eq!(count(&fx, "SELECT count(*) FROM core.accounts").await, 1);
    assert_eq!(count(&fx, "SELECT count(*) FROM core.households").await, 1);
}

#[tokio::test]
async fn wrong_token_is_rate_limited() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    fx.bootstrap().prepare().await.unwrap();
    let token = std::fs::read_to_string(fx.data_dir.path().join("setup-token"))
        .unwrap()
        .trim()
        .to_owned();

    assert_eq!(get(&pages, "/setup").await, StatusCode::NOT_FOUND);
    let wrong = pages
        .clone()
        .oneshot(setup_post("wrong", "root"))
        .await
        .unwrap();
    assert_eq!(wrong.status(), StatusCode::NOT_FOUND);
    for n in 0..3 {
        assert_eq!(
            get(&pages, &format!("/setup?token=wrong{n}")).await,
            StatusCode::NOT_FOUND
        );
    }
    // Five failures: even the right token is refused until the window ends.
    assert_eq!(
        get(&pages, &format!("/setup?token={token}")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    // A valid token does not use up the budget.
    fx.clock.advance_secs(15 * 60);
    for _ in 0..6 {
        assert_eq!(
            get(&pages, &format!("/setup?token={token}")).await,
            StatusCode::OK
        );
    }
}

#[tokio::test]
async fn setup_is_german_for_a_german_browser() {
    let fx = Fixture::new().await;
    let pages = fx.pages();
    fx.bootstrap().prepare().await.unwrap();
    let file = fx.data_dir.path().join("setup-token");
    let token = std::fs::read_to_string(&file).unwrap().trim().to_owned();
    let german = |mut request: Request<Body>| {
        let pages = pages.clone();
        request
            .headers_mut()
            .insert(header::ACCEPT_LANGUAGE, "de".parse().unwrap());
        async move {
            let response = pages.oneshot(request).await.unwrap();
            let status = response.status();
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            (status, String::from_utf8(bytes.to_vec()).unwrap())
        }
    };

    let (status, html) = german(
        request(Method::GET, &format!("/setup?token={token}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for text in [
        "<html lang=\"de\">",
        "<h1>Stube einrichten</h1>",
        "Erstelle das erste Konto für dieses Stube.",
        "Name des Haushalts",
        "Konto erstellen",
    ] {
        assert!(html.contains(text), "{text}: {html}");
    }
    let (status, html) = german(setup_post(&token, "Not A Name")).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(html.contains("Nimm für den Benutzernamen"), "{html}");
    let (status, html) = german(
        request(Method::GET, "/setup?token=wrong")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        html.contains("Dieser Einrichtungslink ist nicht gültig."),
        "{html}"
    );
}
