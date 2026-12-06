//! `/api/v1/me`: the caller's own account, sessions and credentials.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::Fixture;
use http::{Method, StatusCode};
use serde_json::json;
use stube_identity::authn::totp::TotpSecret;
use stube_sdk::principal::{ClientId, Jti, PrincipalKind, Scopes};
use stube_sdk::{Principal, Role};

#[tokio::test]
async fn self_promotion_is_validation_error() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let alice = f.account("alice").await;
    let me = f.principal(alice, None, &["openid"]);
    let read = api.get(&me, "/me").await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.text);
    let etag = read.headers["etag"].to_str().unwrap().to_owned();

    let promoted = api
        .send(
            &me,
            Method::PATCH,
            "/me",
            Some(json!({"display_name": "Alice", "instance_admin": true})),
            &[("if-match", &etag)],
        )
        .await;

    assert_eq!(promoted.status, StatusCode::BAD_REQUEST, "{}", promoted.text);
    assert_eq!(promoted.problem(), "urn:stube:problem:validation");
    assert_eq!(promoted.body["errors"][0]["pointer"], "/instance_admin");
    let after = api.get(&me, "/me").await;
    assert_eq!(after.body["instance_admin"], false);
    assert_eq!(after.body["display_name"], "alice");
    assert_eq!(after.headers["etag"].to_str().unwrap(), etag);

    // A rename with the current tag passes and moves the tag; the old tag is
    // then stale.
    let renamed = api
        .send(
            &me,
            Method::PATCH,
            "/me",
            Some(json!({"display_name": "Alice"})),
            &[("if-match", &etag)],
        )
        .await;
    assert_eq!(renamed.status, StatusCode::OK, "{}", renamed.text);
    assert_eq!(renamed.body["display_name"], "Alice");
    assert_ne!(renamed.headers["etag"].to_str().unwrap(), etag);
    let stale = api
        .send(
            &me,
            Method::PATCH,
            "/me",
            Some(json!({"display_name": "Al"})),
            &[("if-match", &etag)],
        )
        .await;
    assert_eq!(stale.status, StatusCode::PRECONDITION_FAILED);
}

#[tokio::test]
async fn export_contains_no_secrets() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let alice = f.account("alice").await;
    let home = f.household("Home").await;
    f.member(home, alice, "owner").await;
    let secret = TotpSecret::generate().unwrap();
    let code = secret.code_at(stube_identity::clock::Clock::now_unix(f.clock.as_ref()));
    f.passwords()
        .set(alice, "correct horse battery", &secret, &code)
        .await
        .unwrap();
    let codes = f.recovery_codes().regenerate(alice).await.unwrap();
    let me = f.principal(alice, Some((home, Role::Owner)), &["openid"]);

    let export = api.get(&me, "/me/export").await;

    assert_eq!(export.status, StatusCode::OK, "{}", export.text);
    assert_eq!(export.body["account"]["username"], "alice");
    assert_eq!(export.body["memberships"][0]["role"], "owner");
    assert_eq!(
        export.body["memberships"][0]["household_id"],
        home.to_string()
    );
    for secret_text in [
        "argon2".to_owned(),
        secret.to_base32(),
        codes[0].to_string(),
        "phc".to_owned(),
        "hash".to_owned(),
        "totp".to_owned(),
    ] {
        assert!(
            !export.text.to_lowercase().contains(&secret_text.to_lowercase()),
            "export contains {secret_text}: {}",
            export.text
        );
    }
}

#[tokio::test]
async fn session_matches_principal() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let bob = f.account("bob").await;
    let home = f.household("Home").await;
    f.member(home, bob, "member").await;
    let me = f.principal(bob, Some((home, Role::Member)), &["openid", "files:read"]);

    let session = api.get(&me, "/me/session").await;

    assert_eq!(session.status, StatusCode::OK, "{}", session.text);
    assert_eq!(
        session.body,
        json!({
            "account_id": bob.to_string(),
            "household_id": home.to_string(),
            "role": "member",
            "client_id": "stube-app",
            "scopes": ["files:read", "openid"],
            "kind": "user",
        })
    );

    let admin = Principal::mint(
        PrincipalKind::User,
        Jti::new("admin"),
        ["instance:admin"].into_iter().collect::<Scopes>(),
    )
    .with_account_id(bob)
    .with_client_id(ClientId::new("stube-web"));
    let session = api.get(&admin, "/me/session").await;
    assert_eq!(session.status, StatusCode::OK);
    assert_eq!(session.body["household_id"], json!(null));
    assert_eq!(session.body["role"], json!(null));
}

#[tokio::test]
async fn current_household_flagged() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let carol = f.account("carol").await;
    let (a, b, other) = (
        f.household("A").await,
        f.household("B").await,
        f.household("Other").await,
    );
    f.member(a, carol, "admin").await;
    f.member(b, carol, "guest").await;
    let stranger = f.account("stranger").await;
    f.member(other, stranger, "owner").await;
    let me = f.principal(carol, Some((a, Role::Admin)), &["openid"]);

    let listed = api.get(&me, "/me/households").await;

    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text);
    let mut items = listed.body["items"].as_array().unwrap().clone();
    items.sort_by_key(|item| item["name"].as_str().unwrap().to_owned());
    assert_eq!(
        items,
        [
            json!({"id": a.to_string(), "name": "A", "role": "admin", "current": true}),
            json!({"id": b.to_string(), "name": "B", "role": "guest", "current": false}),
        ]
    );
}
