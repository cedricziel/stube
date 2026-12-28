//! App passwords (identity tasks 15.2): HTTP Basic credentials for protocol routes only,
//! looked up by hash, with failures counted in their own buckets and the same account,
//! household and membership checks as access tokens.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::Fixture;
use http::StatusCode;
use stube_identity::authn::throttle::{Bucket, Throttle};
use stube_identity::clock::Clock;
use stube_identity::tokens::app_passwords::{
    AppPasswordError, AppPasswords, CreatedAppPassword, NewAppPassword,
};
use stube_identity::tokens::verify::Resource;
use stube_sdk::principal::{PrincipalKind, Role};
use stube_sdk::{AccountId, HouseholdId, Principal, Problem};

struct Setup {
    fx: Fixture,
    household: HouseholdId,
    account: AccountId,
    created: CreatedAppPassword,
}

fn passwords(fx: &Fixture) -> AppPasswords {
    AppPasswords::new(fx.db().clone(), fx.clock.clone())
}

async fn setup() -> Setup {
    let fx = Fixture::new().await;
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, "member").await;
    let created = passwords(&fx)
        .create(
            account,
            household,
            &NewAppPassword {
                name: "laptop",
                scopes: &["files:read", "files:write"],
            },
        )
        .await
        .unwrap();
    Setup {
        fx,
        household,
        account,
        created,
    }
}

async fn execute(fx: &Fixture, sql: &'static str, bind: uuid::Uuid) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(sql)
        .bind(bind)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

fn assert_unauthenticated(result: Result<Principal, Problem>) {
    let problem = result.unwrap_err();
    assert_eq!(problem.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(problem.type_uri(), "urn:stube:problem:unauthenticated");
}

#[tokio::test]
async fn basic_auth_yields_user_principal() {
    let s = setup().await;

    let principal = stube_sdk::AppPasswordVerifier::verify(
        &passwords(&s.fx),
        "alice",
        s.created.value.as_str(),
    )
    .await
    .unwrap();

    assert_eq!(principal.kind(), PrincipalKind::User);
    assert_eq!(principal.account_id(), Some(s.account));
    assert_eq!(principal.household_id(), Some(s.household));
    assert_eq!(principal.membership_role(), Some(Role::Member));
    assert!(principal.scopes().has("files:read"));
    assert!(principal.scopes().has("files:write"));
    assert_eq!(
        principal
            .client_id()
            .map(|client| client.as_str().to_owned()),
        Some(format!("app-password:{}", s.created.password.id))
    );
    assert_eq!(principal.auth_time(), None);
}

#[tokio::test]
async fn rejected_on_api_route() {
    let s = setup().await;

    // An app password is never a bearer token, for `/api` or `/mcp`.
    for resource in [Resource::Api, Resource::Mcp] {
        let result =
            s.fx.token_verifier(resource)
                .verify(s.created.value.as_str())
                .await;
        assert_unauthenticated(result);
    }
}

#[tokio::test]
async fn sixth_failure_rate_limited() {
    let s = setup().await;
    let service = passwords(&s.fx);

    for attempt in 1..=5 {
        let wrong = format!("stube_app_{}", "A".repeat(43));
        let result = stube_sdk::AppPasswordVerifier::verify(&service, "alice", &wrong).await;
        assert_eq!(
            result.unwrap_err().status(),
            StatusCode::UNAUTHORIZED,
            "attempt {attempt}"
        );
    }

    let sixth = stube_sdk::AppPasswordVerifier::verify(
        &service,
        "alice",
        &format!("stube_app_{}", "B".repeat(43)),
    )
    .await
    .unwrap_err();

    assert_eq!(sixth.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(sixth.type_uri(), "urn:stube:problem:rate-limited");
}

#[tokio::test]
async fn valid_password_ignores_login_throttle() {
    let s = setup().await;
    let throttle = Throttle::new(s.fx.db().clone());
    // Five failed password sign-ins would block the username's login bucket.
    let now = s.fx.clock.now();
    for _ in 0..5 {
        let _reserved = throttle
            .reserve(Bucket::LoginUsername, "alice", now)
            .await
            .unwrap();
    }

    let principal = stube_sdk::AppPasswordVerifier::verify(
        &passwords(&s.fx),
        "alice",
        s.created.value.as_str(),
    )
    .await
    .unwrap();

    assert_eq!(principal.account_id(), Some(s.account));
}

#[tokio::test]
async fn valid_password_signs_in_while_its_username_is_throttled() {
    let s = setup().await;
    let service = passwords(&s.fx);
    let wrong = format!("stube_app_{}", "A".repeat(43));
    for _ in 0..5 {
        let refused = service.authenticate("alice", &wrong).await.unwrap_err();
        assert!(matches!(refused, AppPasswordError::Unauthenticated));
    }

    // Wrong ones do not hold up the valid one, and it does not pardon them.
    for _ in 0..2 {
        let refused = service.authenticate("alice", &wrong).await.unwrap_err();
        assert!(matches!(refused, AppPasswordError::RateLimited(_)));
        let principal = service
            .authenticate("alice", s.created.value.as_str())
            .await
            .unwrap();
        assert_eq!(principal.account_id(), Some(s.account));
    }
}

#[tokio::test]
async fn disabled_account_rejected() {
    let s = setup().await;
    execute(
        &s.fx,
        "UPDATE core.accounts SET status = 'disabled' WHERE id = $1",
        s.account.uuid(),
    )
    .await;

    let result = stube_sdk::AppPasswordVerifier::verify(
        &passwords(&s.fx),
        "alice",
        s.created.value.as_str(),
    )
    .await;

    assert_unauthenticated(result);
}

#[tokio::test]
async fn suspended_household_rejected() {
    let s = setup().await;
    execute(
        &s.fx,
        "INSERT INTO core.household_settings (household_id, suspended_at) \
         VALUES ($1, now()) ON CONFLICT (household_id) DO UPDATE SET suspended_at = now()",
        s.household.uuid(),
    )
    .await;

    let result = stube_sdk::AppPasswordVerifier::verify(
        &passwords(&s.fx),
        "alice",
        s.created.value.as_str(),
    )
    .await;

    assert_unauthenticated(result);
}

#[tokio::test]
async fn leaving_or_removal_deletes_the_passwords_of_that_household_only() {
    for leaves in [true, false] {
        let s = setup().await;
        let owner = s.fx.account("olivia").await;
        s.fx.member(s.household, owner, "owner").await;
        let other = s.fx.household("Cabin").await;
        s.fx.member(other, s.account, "member").await;
        let service = passwords(&s.fx);
        let new = NewAppPassword {
            name: "phone",
            scopes: &["files:read"],
        };
        let elsewhere = service.create(s.account, other, &new).await.unwrap();
        let owners = service.create(owner, s.household, &new).await.unwrap();
        let actor = if leaves { s.account } else { owner };

        stube_identity::accounts::Accounts::new(s.fx.db().clone())
            .remove_member(s.household, actor, s.account)
            .await
            .unwrap();
        s.fx.member(s.household, s.account, "member").await;

        let old =
            stube_sdk::AppPasswordVerifier::verify(&service, "alice", s.created.value.as_str())
                .await;
        assert_unauthenticated(old);
        for (username, kept) in [("alice", &elsewhere), ("olivia", &owners)] {
            stube_sdk::AppPasswordVerifier::verify(&service, username, kept.value.as_str())
                .await
                .unwrap();
        }
    }
}

#[tokio::test]
async fn a_password_made_before_the_membership_is_refused() {
    let s = setup().await;
    let owner = s.fx.account("olivia").await;
    s.fx.member(s.household, owner, "owner").await;
    let accounts = stube_identity::accounts::Accounts::new(s.fx.db().clone());
    let service = passwords(&s.fx);
    let new = NewAppPassword {
        name: "phone",
        scopes: &["files:read"],
    };
    accounts
        .remove_member(s.household, owner, s.account)
        .await
        .unwrap();
    // As when a request that was under way stores it after the removal.
    let late = service.create(s.account, s.household, &new).await.unwrap();
    s.fx.member(s.household, s.account, "member").await;
    let own = service.create(s.account, s.household, &new).await.unwrap();

    for role in [Role::Member, Role::Guest] {
        accounts
            .change_role(s.household, owner, s.account, role)
            .await
            .unwrap();
        let refused =
            stube_sdk::AppPasswordVerifier::verify(&service, "alice", late.value.as_str()).await;
        assert_unauthenticated(refused);
        stube_sdk::AppPasswordVerifier::verify(&service, "alice", own.value.as_str())
            .await
            .unwrap();
    }
}
