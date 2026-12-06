//! Browser sessions: opaque cookie, hashed at rest, 7 days idle and 30 days
//! absolute.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::net::IpAddr;

use stube_identity::accounts::{Accounts, NewAccount};
use stube_identity::authn::session::{Amr, NewSession, SESSION_COOKIE, Sessions};
use stube_identity::clock::Clock;
use stube_sdk::AccountId;

use common::Fixture;

async fn alice(fx: &Fixture) -> AccountId {
    Accounts::new(fx.db().clone())
        .create(NewAccount::person("alice", "Alice"))
        .await
        .unwrap()
        .id
}

fn new_session(account: AccountId, now: time::OffsetDateTime) -> NewSession {
    NewSession {
        account,
        restricted: false,
        amr: vec![Amr::Hwk],
        auth_time: now,
        ip: Some("192.0.2.1".parse::<IpAddr>().unwrap()),
        user_agent: Some("test".into()),
    }
}

async fn rows(fx: &Fixture) -> i64 {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let n = sqlx::query_scalar("SELECT count(*) FROM core.sessions")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    n
}

#[tokio::test]
async fn idle_session_expires() {
    let fx = Fixture::new().await;
    let sessions = fx.sessions();
    let alice = alice(&fx).await;
    let (token, created) = sessions
        .create(new_session(alice, fx.clock.now()))
        .await
        .unwrap();

    let found = sessions.lookup(token.expose()).await.unwrap().unwrap();
    assert_eq!(found.id, created.id);
    assert_eq!(found.account, alice);

    // Activity within 7 days keeps it alive, up to 30 days in all.
    for _ in 0..4 {
        fx.clock.advance_secs(6 * 24 * 3600);
        assert!(sessions.lookup(token.expose()).await.unwrap().is_some());
    }
    fx.clock.advance_secs(6 * 24 * 3600 + 1);
    assert!(
        sessions.lookup(token.expose()).await.unwrap().is_none(),
        "past 30 days"
    );
    assert_eq!(rows(&fx).await, 0);

    // Seven idle days end a session and delete its row.
    let (token, _) = sessions
        .create(new_session(alice, fx.clock.now()))
        .await
        .unwrap();
    fx.clock.advance_secs(7 * 24 * 3600);
    assert!(sessions.lookup(token.expose()).await.unwrap().is_none());
    assert_eq!(rows(&fx).await, 0);
}

#[tokio::test]
async fn session_token_is_stored_hashed_and_ends_on_logout() {
    let fx = Fixture::new().await;
    let sessions = fx.sessions();
    let alice = alice(&fx).await;
    let (token, _) = sessions
        .create(new_session(alice, fx.clock.now()))
        .await
        .unwrap();

    let mut tx = fx.db().instance_tx().await.unwrap();
    let hash: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM core.sessions")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(hash, token.hash().as_bytes());
    assert!(
        !hash
            .windows(8)
            .any(|w| token.expose().as_bytes().windows(8).any(|t| t == w))
    );

    assert!(sessions.lookup("not a token").await.unwrap().is_none());
    sessions.end(token.expose()).await.unwrap();
    assert!(sessions.lookup(token.expose()).await.unwrap().is_none());

    // Disabling the account ends its sessions' use.
    let (token, _) = sessions
        .create(new_session(alice, fx.clock.now()))
        .await
        .unwrap();
    Accounts::new(fx.db().clone())
        .set_status(alice, stube_identity::accounts::AccountStatus::Disabled)
        .await
        .unwrap();
    assert!(sessions.lookup(token.expose()).await.unwrap().is_none());
}

#[tokio::test]
async fn cookie_attributes_are_strict() {
    let fx = Fixture::new().await;
    let sessions = fx.sessions();
    let alice = alice(&fx).await;
    let (token, _) = sessions
        .create(new_session(alice, fx.clock.now()))
        .await
        .unwrap();

    let cookie = Sessions::cookie(&token);
    let cookie = cookie.to_str().unwrap();
    assert!(
        cookie.starts_with(&format!("{SESSION_COOKIE}={}", token.expose())),
        "{cookie}"
    );
    assert_eq!(SESSION_COOKIE, "__Host-stube_session");
    let attributes: Vec<&str> = cookie.split("; ").skip(1).collect();
    for required in [
        "Path=/",
        "Secure",
        "HttpOnly",
        "SameSite=Lax",
        "Max-Age=2592000",
    ] {
        assert!(attributes.contains(&required), "{cookie}");
    }
    assert!(!cookie.contains("Domain"), "{cookie}");

    let cleared = Sessions::clear_cookie();
    let cleared = cleared.to_str().unwrap();
    assert!(
        cleared.starts_with(&format!("{SESSION_COOKIE}=;")),
        "{cleared}"
    );
    assert!(cleared.contains("Max-Age=0"), "{cleared}");
    assert!(
        cleared.contains("Secure") && cleared.contains("Path=/"),
        "{cleared}"
    );
}

#[tokio::test]
async fn abandoned_sessions_are_swept_and_user_agent_capped() {
    let fx = Fixture::new().await;
    let sessions = fx.sessions();
    let alice = alice(&fx).await;
    let mut abandoned = new_session(alice, fx.clock.now());
    abandoned.user_agent = Some("ü".repeat(1000));
    sessions.create(abandoned).await.unwrap();
    let mut tx = fx.db().instance_tx().await.unwrap();
    let stored: String = sqlx::query_scalar("SELECT user_agent FROM core.sessions")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(stored.len() <= 512 && stored.chars().all(|c| c == 'ü'));

    fx.clock.advance_secs(7 * 24 * 3600);
    sessions
        .create(new_session(alice, fx.clock.now()))
        .await
        .unwrap();
    assert_eq!(rows(&fx).await, 1, "the abandoned session was swept");
}

#[tokio::test]
async fn cookie_is_not_a_bearer() {
    use stube_identity::tokens::verify::Resource;
    let fx = Fixture::new().await;
    fx.signing_keys().rotate().await.unwrap();
    let account = alice(&fx).await;
    let household = fx.household("Home").await;
    fx.member(household, account, "owner").await;
    let (token, _) = fx
        .sessions()
        .create(new_session(account, fx.clock.now()))
        .await
        .unwrap();
    for resource in [Resource::Api, Resource::Mcp] {
        let problem = fx
            .token_verifier(resource)
            .verify(token.expose())
            .await
            .unwrap_err();
        assert_eq!(problem.type_uri(), "urn:stube:problem:unauthenticated");
    }
}

/// Amendment I5: signing out of the web desktop also ends the identity
/// login session its `__Host-stube_session` cookie names.
#[tokio::test]
async fn end_browser_session_deletes_row() {
    let fx = Fixture::new().await;
    let sessions = fx.sessions();
    let alice = alice(&fx).await;
    let (token, _) = sessions
        .create(new_session(alice, fx.clock.now()))
        .await
        .unwrap();
    let (other, _) = sessions
        .create(new_session(alice, fx.clock.now()))
        .await
        .unwrap();
    let service = fx.web_token_service().await;

    service.end_browser_session(token.expose()).await.unwrap();
    assert!(sessions.lookup(token.expose()).await.unwrap().is_none());
    assert_eq!(rows(&fx).await, 1);
    // Unknown and malformed values end nothing and are no error; ending
    // twice is harmless.
    for value in [token.expose(), "not a token", ""] {
        service.end_browser_session(value).await.unwrap();
    }
    assert!(sessions.lookup(other.expose()).await.unwrap().is_some());
}
