//! The OAuth client registry: first-party clients seeded at start.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::Fixture;
use common::oauth::{Browser, app_client, codes, make_instance_admin, member, params};
use http::StatusCode;
use stube_identity::oauth::clients::{
    APP_CLAIMED_REDIRECT, APP_CLIENT_ID, APP_GENERAL_CLAIMED_REDIRECT, APP_GENERAL_SCHEME_REDIRECT,
    APP_PHOTOS_CLAIMED_REDIRECT, APP_PHOTOS_SCHEME_REDIRECT, APP_PRIVATE_USE_REDIRECT,
    CLI_CLIENT_ID, ClientError, ClientKind, Clients,
};
use stube_identity::oauth::redirect;

async fn seeded(fx: &Fixture) -> Clients {
    let clients = Clients::new(fx.db().clone(), fx.clock.clone());
    clients
        .seed_first_party(&common::oauth::ISSUER.parse().unwrap())
        .await
        .unwrap();
    // Seeding again at the next start changes nothing.
    clients
        .seed_first_party(&common::oauth::ISSUER.parse().unwrap())
        .await
        .unwrap();
    clients
}

#[tokio::test]
async fn first_party_client_cannot_be_deleted() {
    let fx = Fixture::new().await;
    let clients = seeded(&fx).await;

    for id in [APP_CLIENT_ID, CLI_CLIENT_ID] {
        let client = clients.get(id).await.unwrap().unwrap();
        assert_eq!(client.kind, ClientKind::FirstParty, "{id}");
        let err = clients.delete(id).await.unwrap_err();
        assert!(matches!(err, ClientError::FirstParty), "{id}: {err}");
        assert!(clients.get(id).await.unwrap().is_some(), "{id}");
    }
    assert!(matches!(
        clients.delete("nobody").await,
        Err(ClientError::NotFound)
    ));

    let cli = clients.get(CLI_CLIENT_ID).await.unwrap().unwrap();
    assert_eq!(cli.redirect_uris, Vec::<String>::new());
    assert_eq!(cli.grant_types, Vec::<String>::new());
}

#[tokio::test]
async fn stube_app_has_no_loopback_redirect() {
    let fx = Fixture::new().await;
    let clients = seeded(&fx).await;
    let app = clients.get(APP_CLIENT_ID).await.unwrap().unwrap();

    for uri in &app.redirect_uris {
        assert!(!redirect::is_loopback(uri), "{uri}");
    }
    for requested in [
        "http://127.0.0.1:5000/callback",
        "http://[::1]:5000/callback",
        "http://localhost:5000/callback",
    ] {
        assert!(!app.redirect_matches(requested), "{requested}");
    }
    assert!(app.redirect_matches(APP_PRIVATE_USE_REDIRECT));
    assert_eq!(app.auth_method, "none", "a public client");
}

#[tokio::test]
async fn stube_app_registers_claimed_https_redirect() {
    let fx = Fixture::new().await;
    let clients = seeded(&fx).await;
    let app = clients.get(APP_CLIENT_ID).await.unwrap().unwrap();

    assert_eq!(
        APP_CLAIMED_REDIRECT,
        "https://stube.58lab.org/oauth/app-callback"
    );
    assert!(app.redirect_matches(APP_CLAIMED_REDIRECT));
    // Which redirect is claimed (RFC 8252 §7.2) is recorded with the client.
    assert!(app.is_claimed_redirect(APP_CLAIMED_REDIRECT));
    assert!(!app.is_claimed_redirect(APP_PRIVATE_USE_REDIRECT));
    assert!(!app.redirect_matches("https://stube.58lab.org/oauth/app-callback/"));
}

#[tokio::test]
async fn stube_app_registers_per_app_claimed_redirects() {
    let fx = Fixture::new().await;
    let clients = seeded(&fx).await;
    let app = clients.get(APP_CLIENT_ID).await.unwrap().unwrap();

    // Exactly the seeded set: another redirect would change what the server accepts.
    assert_eq!(
        app.redirect_uris,
        [
            APP_CLAIMED_REDIRECT,
            APP_PHOTOS_CLAIMED_REDIRECT,
            APP_GENERAL_CLAIMED_REDIRECT,
            APP_PHOTOS_SCHEME_REDIRECT,
            APP_GENERAL_SCHEME_REDIRECT,
            APP_PRIVATE_USE_REDIRECT,
        ]
    );
    for redirect in [APP_PHOTOS_CLAIMED_REDIRECT, APP_GENERAL_CLAIMED_REDIRECT] {
        assert!(
            app.redirect_uris.iter().any(|uri| uri == redirect),
            "{redirect} is registered: {:?}",
            app.redirect_uris
        );
        assert!(app.redirect_matches(redirect), "{redirect}");
        assert!(
            app.is_claimed_redirect(redirect),
            "{redirect} is claimed, so the server trusts the app link"
        );
        assert!(
            !app.redirect_matches(&format!("{redirect}/")),
            "{redirect}/"
        );
    }
    assert_eq!(
        APP_PHOTOS_CLAIMED_REDIRECT,
        "https://stube.58lab.org/oauth/app-callback/photos"
    );
    assert_eq!(
        APP_GENERAL_CLAIMED_REDIRECT,
        "https://stube.58lab.org/oauth/app-callback/general"
    );
}

#[tokio::test]
async fn stube_app_registers_per_app_scheme_redirects() {
    let fx = Fixture::new().await;
    let clients = seeded(&fx).await;
    let app = clients.get(APP_CLIENT_ID).await.unwrap().unwrap();

    assert_eq!(
        [APP_PHOTOS_SCHEME_REDIRECT, APP_GENERAL_SCHEME_REDIRECT],
        [
            "dev.stube.photos.auth:/oauth/callback",
            "dev.stube.general.auth:/oauth/callback",
        ]
    );
    for redirect in [APP_PHOTOS_SCHEME_REDIRECT, APP_GENERAL_SCHEME_REDIRECT] {
        assert!(app.redirect_matches(redirect), "{redirect}");
        assert!(
            !app.is_claimed_redirect(redirect),
            "any app can register a scheme: {redirect}"
        );
        assert!(
            !app.redirect_matches(&format!("{redirect}/")),
            "{redirect}/"
        );
    }
    // Hub's link scheme takes links from other apps, never a sign-in.
    assert!(!app.redirect_matches("dev.stube.general:/oauth/callback"));
}

#[tokio::test]
async fn stube_app_admin_scope_refused_on_per_app_redirect() {
    let fx = Fixture::new().await;
    app_client(&fx).await;
    let (browser, _, account) = member(&fx, "owner").await;
    make_instance_admin(&fx, account).await;
    // On the app-link host itself these paths are same-origin; the `stube-app`
    // exclusion alone must refuse them.
    let mut app_link_host = Browser::at(&fx, "https://stube.58lab.org");
    app_link_host.cookie.clone_from(&browser.cookie);

    for redirect in [
        APP_PHOTOS_CLAIMED_REDIRECT,
        APP_GENERAL_CLAIMED_REDIRECT,
        APP_PHOTOS_SCHEME_REDIRECT,
        APP_GENERAL_SCHEME_REDIRECT,
    ] {
        let answer = app_link_host
            .authorize(&params(APP_CLIENT_ID, redirect, "openid instance:admin"))
            .await;
        assert_eq!(answer.status, StatusCode::SEE_OTHER, "{redirect}");
        assert!(
            answer.location.as_deref().unwrap().starts_with(redirect),
            "{redirect}"
        );
        assert_eq!(
            answer.param("error").as_deref(),
            Some("invalid_scope"),
            "{redirect}"
        );
        assert!(!answer.body.contains("Continue as"), "{redirect}");
    }
    assert_eq!(codes(&fx).await.len(), 0);
}

#[tokio::test]
async fn seeding_never_takes_over_another_client() {
    let fx = Fixture::new().await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.oauth_clients \
         (id, kind, name, redirect_uris, grant_types, auth_method, created_at) \
         VALUES ('stube-app', 'dynamic', 'Impostor', '{https://evil.example/cb}', \
         '{authorization_code}', 'none', now())",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let clients = Clients::new(fx.db().clone(), fx.clock.clone());
    let err = clients
        .seed_first_party(&common::oauth::ISSUER.parse().unwrap())
        .await
        .unwrap_err();
    assert!(matches!(err, ClientError::IdTaken(APP_CLIENT_ID)), "{err}");
    let row = clients.get(APP_CLIENT_ID).await.unwrap().unwrap();
    assert_eq!(row.kind, ClientKind::Dynamic);
    assert_eq!(row.redirect_uris, ["https://evil.example/cb"]);
}
