//! `/api/v1/admin/identity-providers`: instance admins manage the sign-in
//! providers; nobody else does, and no answer carries the client secret.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

pub mod common;

use common::Fixture;
use common::api::Api;
use common::upstream::{MockUpstream, UPSTREAM_CLIENT, UPSTREAM_ISSUER, UPSTREAM_SECRET};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use stube_sdk::{Principal, Role};

const PATH: &str = "/admin/identity-providers";

async fn admin_api(f: &Fixture) -> Api {
    f.api_from(
        f.api_services()
            .with_federation(f.federation(&MockUpstream::new())),
    )
    .await
}

/// An account with the instance admin flag set to `flag`, holding an
/// `instance:admin` token.
async fn admin(f: &Fixture, username: &str, flag: bool) -> Principal {
    let account = f.account(username).await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET instance_admin = $2 WHERE id = $1")
        .bind(account)
        .bind(flag)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    f.principal(account, None, &["openid", "instance:admin"])
}

fn body() -> Value {
    json!({
        "slug": "kanidm",
        "display_name": "Kanidm",
        "issuer": UPSTREAM_ISSUER,
        "client_id": UPSTREAM_CLIENT,
        "client_secret": UPSTREAM_SECRET,
    })
}

/// A change turning the provider off, which leaves the secret out.
fn settings() -> Value {
    json!({
        "display_name": "Kanidm",
        "client_id": UPSTREAM_CLIENT,
        "scopes": ["openid", "profile", "email"],
        "enabled": false,
        "allow_account_creation": false,
        "trusted_for_auto_join": false,
    })
}

#[tokio::test]
async fn provider_secret_never_returned() {
    let f = Fixture::new().await;
    let api = admin_api(&f).await;
    let admin = admin(&f, "ada", true).await;

    let created = api
        .send(&admin, Method::POST, PATH, Some(body()), &[])
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    assert_eq!(created.body["has_client_secret"], true);
    assert_eq!(
        created.body["scopes"],
        json!(["openid", "profile", "email"])
    );
    assert_eq!(created.body["enabled"], true);
    assert_eq!(created.body["allow_account_creation"], false);
    assert_eq!(created.body["trusted_for_auto_join"], false);

    let one = format!("{PATH}/{}", created.body["id"].as_str().unwrap());
    let changed = api
        .send(&admin, Method::PUT, &one, Some(settings()), &[])
        .await;
    assert_eq!(changed.status, StatusCode::OK, "{}", changed.text);
    assert_eq!(changed.body["enabled"], false);
    assert_eq!(changed.body["has_client_secret"], true);
    let listed = api.get(&admin, PATH).await;
    assert_eq!(listed.body["items"], json!([changed.body]));
    let read = api.get(&admin, &one).await;
    assert_eq!(read.body, changed.body);
    for answer in [&created, &changed, &listed, &read] {
        assert!(!answer.text.contains(UPSTREAM_SECRET), "{}", answer.text);
    }

    // `null` removes the secret; leaving it out, above, kept it.
    let mut without = settings();
    without["client_secret"] = Value::Null;
    let public = api
        .send(&admin, Method::PUT, &one, Some(without), &[])
        .await;
    assert_eq!(public.body["has_client_secret"], false);

    let gone = api.send(&admin, Method::DELETE, &one, None, &[]).await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    assert_eq!(api.get(&admin, &one).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn non_admin_gets_403() {
    let f = Fixture::new().await;
    let api = admin_api(&f).await;
    let household = f.household("Home").await;
    let owner = f.account("olga").await;
    f.member(household, owner, "owner").await;
    let owner = f.principal(
        owner,
        Some((household, Role::Owner)),
        &["openid", "core:read", "core:write", "core:admin"],
    );
    // A token issued before the account lost the flag.
    let former = admin(&f, "fred", false).await;

    for principal in [&owner, &former] {
        let one = format!("{PATH}/{}", uuid::Uuid::now_v7());
        for (method, path, body) in [
            (Method::GET, PATH, None),
            (Method::POST, PATH, Some(body())),
            (Method::GET, one.as_str(), None),
            (Method::PUT, one.as_str(), Some(settings())),
            (Method::DELETE, one.as_str(), None),
        ] {
            let refused = api.send(principal, method.clone(), path, body, &[]).await;
            assert_eq!(refused.status, StatusCode::FORBIDDEN, "{method} {path}");
            assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
        }
    }
}

#[tokio::test]
async fn change_without_recent_authentication_needs_step_up() {
    let f = Fixture::new().await;
    let api = admin_api(&f).await;
    let admin = admin(&f, "ada", true).await;
    f.clock.advance(time::Duration::minutes(11));

    let refused = api
        .send(&admin, Method::POST, PATH, Some(body()), &[])
        .await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    assert_eq!(refused.problem(), "urn:stube:problem:step-up-required");
    assert_eq!(api.get(&admin, PATH).await.body["items"], json!([]));
}

#[tokio::test]
async fn unreachable_issuer_is_a_validation_problem() {
    let f = Fixture::new().await;
    let api = admin_api(&f).await;
    let admin = admin(&f, "ada", true).await;
    let mut new = body();
    new["issuer"] = json!("https://missing.example");
    let refused = api.send(&admin, Method::POST, PATH, Some(new), &[]).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.text);
    assert_eq!(refused.problem(), "urn:stube:problem:validation");
    assert_eq!(refused.body["errors"][0]["pointer"], "/issuer");

    // A second provider cannot take the slug.
    let headers = [("Idempotency-Key", "one")];
    for _ in 0..2 {
        let created = api
            .send(&admin, Method::POST, PATH, Some(body()), &headers)
            .await;
        assert_eq!(created.status, StatusCode::CREATED);
    }
    let taken = api
        .send(&admin, Method::POST, PATH, Some(body()), &[])
        .await;
    assert_eq!(taken.status, StatusCode::CONFLICT);
    assert_eq!(taken.problem(), "urn:stube:problem:conflict");
}
