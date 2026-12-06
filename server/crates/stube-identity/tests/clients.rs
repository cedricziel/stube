//! The OAuth client registry: first-party clients seeded at start.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use stube_identity::oauth::clients::{
    APP_CLAIMED_REDIRECT, APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, CLI_CLIENT_ID, ClientError,
    ClientKind, Clients,
};
use stube_identity::oauth::redirect;

use common::Fixture;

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
    assert_eq!(
        app.redirect_uris,
        [APP_CLAIMED_REDIRECT, APP_PRIVATE_USE_REDIRECT]
    );
    assert!(app.redirect_matches(APP_CLAIMED_REDIRECT));
    // Which redirect is claimed (RFC 8252 §7.2) is recorded with the client.
    assert!(app.is_claimed_redirect(APP_CLAIMED_REDIRECT));
    assert!(!app.is_claimed_redirect(APP_PRIVATE_USE_REDIRECT));
    assert!(!app.redirect_matches("https://stube.58lab.org/oauth/app-callback/"));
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
