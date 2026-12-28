//! Personal access tokens (identity tasks 15.1): a PAT authenticates `/api` in its own
//! household, never `/mcp`, and only while its account, household and membership stand;
//! creation enforces step-up, at most a year, and no wider scopes than the role.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::Fixture;
use http::StatusCode;
use serde_json::json;
use stube_identity::tokens::pat::{
    CreatedPersonalToken, NewPersonalToken, PersonalAccessTokens, PersonalTokenError,
};
use stube_identity::tokens::verify::Resource;
use stube_sdk::principal::{PrincipalKind, Role};
use stube_sdk::{AccountId, HouseholdId, Principal, Problem};

struct Setup {
    fx: Fixture,
    household: HouseholdId,
    account: AccountId,
    created: CreatedPersonalToken,
}

fn pats(fx: &Fixture) -> PersonalAccessTokens {
    PersonalAccessTokens::new(fx.db().clone(), fx.clock.clone())
}

fn new(scopes: &'static [&'static str]) -> NewPersonalToken<'static> {
    NewPersonalToken {
        name: "backup",
        scopes,
        expires_in_days: None,
    }
}

async fn setup() -> Setup {
    let fx = Fixture::new().await;
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, "member").await;
    let created = pats(&fx)
        .create(
            account,
            household,
            Some(Role::Member),
            &new(&["files:read"]),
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

async fn verify(fx: &Fixture, resource: Resource, token: &str) -> Result<Principal, Problem> {
    fx.token_verifier(resource).verify(token).await
}

fn assert_unauthenticated(result: Result<Principal, Problem>) {
    let problem = result.unwrap_err();
    assert_eq!(problem.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(problem.type_uri(), "urn:stube:problem:unauthenticated");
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

#[tokio::test]
async fn pat_authenticates_in_its_household_only() {
    let s = setup().await;

    let principal = verify(&s.fx, Resource::Api, s.created.value.as_str())
        .await
        .unwrap();

    assert_eq!(principal.kind(), PrincipalKind::User);
    assert_eq!(principal.account_id(), Some(s.account));
    assert_eq!(principal.household_id(), Some(s.household));
    assert_eq!(principal.membership_role(), Some(Role::Member));
    assert!(principal.scopes().has("files:read"));
    assert_eq!(
        principal
            .client_id()
            .map(|client| client.as_str().to_owned()),
        Some(format!("pat:{}", s.created.token.id))
    );

    // The token acts only while its membership holds.
    execute(
        &s.fx,
        "DELETE FROM core.memberships WHERE account_id = $1",
        s.account.uuid(),
    )
    .await;
    assert_unauthenticated(verify(&s.fx, Resource::Api, s.created.value.as_str()).await);
}

#[tokio::test]
async fn pat_rejected_at_mcp() {
    let s = setup().await;

    assert_unauthenticated(verify(&s.fx, Resource::Mcp, s.created.value.as_str()).await);
}

#[tokio::test]
async fn instance_admin_pat_rejected() {
    let s = setup().await;

    let error = pats(&s.fx)
        .create(
            s.account,
            s.household,
            Some(Role::Owner),
            &new(&["instance:admin"]),
        )
        .await
        .unwrap_err();

    assert!(matches!(error, PersonalTokenError::InvalidScope(ref s) if s == "instance:admin"));
}

#[tokio::test]
async fn disabled_account_pat_rejected() {
    let s = setup().await;
    verify(&s.fx, Resource::Api, s.created.value.as_str())
        .await
        .unwrap();

    execute(
        &s.fx,
        "UPDATE core.accounts SET status = 'disabled' WHERE id = $1",
        s.account.uuid(),
    )
    .await;

    assert_unauthenticated(verify(&s.fx, Resource::Api, s.created.value.as_str()).await);
}

#[tokio::test]
async fn suspended_household_pat_rejected() {
    let s = setup().await;
    verify(&s.fx, Resource::Api, s.created.value.as_str())
        .await
        .unwrap();

    execute(
        &s.fx,
        "INSERT INTO core.household_settings (household_id, suspended_at) \
         VALUES ($1, now()) ON CONFLICT (household_id) DO UPDATE SET suspended_at = now()",
        s.household.uuid(),
    )
    .await;

    assert_unauthenticated(verify(&s.fx, Resource::Api, s.created.value.as_str()).await);
}

#[tokio::test]
async fn pat_expiry_beyond_a_year_is_rejected() {
    let s = setup().await;

    let error = pats(&s.fx)
        .create(
            s.account,
            s.household,
            Some(Role::Member),
            &NewPersonalToken {
                expires_in_days: Some(366),
                ..new(&["files:read"])
            },
        )
        .await
        .unwrap_err();

    assert!(matches!(error, PersonalTokenError::ExpiryTooLong));
}

#[tokio::test]
async fn member_pat_with_core_admin_is_rejected() {
    let s = setup().await;

    let error = pats(&s.fx)
        .create(
            s.account,
            s.household,
            Some(Role::Member),
            &new(&["core:admin"]),
        )
        .await
        .unwrap_err();

    assert!(matches!(error, PersonalTokenError::Forbidden));
}

#[tokio::test]
async fn pat_creation_returns_the_value_once_and_lists_it() {
    let s = setup().await;
    let api = s.fx.api().await;
    let principal = s.fx.principal(
        s.account,
        Some((s.household, Role::Member)),
        &["core:write"],
    );

    let created = api
        .send(
            &principal,
            http::Method::POST,
            "/me/tokens",
            Some(json!({ "name": "laptop", "scopes": ["files:read", "files:write"] })),
            &[],
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.body);
    let value = created.body["token"].as_str().unwrap();
    assert!(value.starts_with("stube_pat_"), "{value}");
    let id = created.body["id"].as_str().unwrap();
    assert_eq!(created.body["name"], "laptop");
    assert_eq!(
        created.body["household_id"].as_str().unwrap(),
        s.household.to_string()
    );

    let listed = api
        .send(&principal, http::Method::GET, "/me/tokens", None, &[])
        .await;
    assert_eq!(listed.status, StatusCode::OK, "{:?}", listed.body);
    let items = listed.body["items"].as_array().unwrap();
    let laptop = items
        .iter()
        .find(|item| item["id"] == id)
        .unwrap_or_else(|| panic!("the created token is not listed: {items:?}"));
    assert_eq!(laptop["name"], "laptop");
    assert_eq!(laptop["prefix"], created.body["prefix"]);
    assert!(!listed.text.contains(value), "the list leaks the token");

    // The created token authenticates; revoking it stops that at once.
    verify(&s.fx, Resource::Api, value).await.unwrap();
    let revoked = api
        .send(
            &principal,
            http::Method::DELETE,
            &format!("/me/tokens/{id}"),
            None,
            &[],
        )
        .await;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT);
    assert_unauthenticated(verify(&s.fx, Resource::Api, value).await);
}

/// The Settings page adds the new password to its list from this answer.
#[tokio::test]
async fn app_password_creation_answers_with_what_its_list_shows() {
    let s = setup().await;
    let api = s.fx.api().await;
    let principal = s.fx.principal(
        s.account,
        Some((s.household, Role::Member)),
        &["core:write"],
    );

    let created = api
        .send(
            &principal,
            http::Method::POST,
            "/me/app-passwords",
            Some(json!({ "name": "phone", "scopes": ["files:read"] })),
            &[],
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:?}", created.body);
    let listed = api
        .send(
            &principal,
            http::Method::GET,
            "/me/app-passwords",
            None,
            &[],
        )
        .await;

    let mut shown = created.body.clone();
    let value = shown.as_object_mut().unwrap().remove("password").unwrap();
    assert!(!listed.text.contains(value.as_str().unwrap()));
    assert_eq!(listed.body["items"], json!([shown]));
    assert!(created.body["created_at"].is_string(), "{:?}", created.body);
}

#[tokio::test]
async fn pat_creation_needs_step_up() {
    let s = setup().await;
    let api = s.fx.api().await;
    let mut principal = s.fx.principal(
        s.account,
        Some((s.household, Role::Member)),
        &["core:write"],
    );
    principal = principal.with_auth_time(
        s.fx.now() - stube_identity::api::STEP_UP_MAX_AGE - time::Duration::seconds(1),
    );

    let response = api
        .send(
            &principal,
            http::Method::POST,
            "/me/tokens",
            Some(json!({ "name": "backup", "scopes": ["files:read"] })),
            &[],
        )
        .await;

    assert_eq!(
        response.status,
        StatusCode::UNAUTHORIZED,
        "{:?}",
        response.body
    );
    assert_eq!(response.problem(), "urn:stube:problem:step-up-required");
}

#[tokio::test]
async fn leaving_or_removal_deletes_the_tokens_of_that_household_only() {
    for leaves in [true, false] {
        let s = setup().await;
        let owner = s.fx.account("olivia").await;
        s.fx.member(s.household, owner, "owner").await;
        let other = s.fx.household("Cabin").await;
        s.fx.member(other, s.account, "member").await;
        let service = pats(&s.fx);
        let request = new(&["files:read"]);
        let elsewhere = service
            .create(s.account, other, Some(Role::Member), &request)
            .await
            .unwrap();
        let owners = service
            .create(owner, s.household, Some(Role::Owner), &request)
            .await
            .unwrap();
        let actor = if leaves { s.account } else { owner };

        stube_identity::accounts::Accounts::new(s.fx.db().clone())
            .remove_member(s.household, actor, s.account)
            .await
            .unwrap();
        s.fx.member(s.household, s.account, "member").await;

        assert_unauthenticated(verify(&s.fx, Resource::Api, s.created.value.as_str()).await);
        for kept in [&elsewhere, &owners] {
            verify(&s.fx, Resource::Api, kept.value.as_str())
                .await
                .unwrap();
        }
    }
}

#[tokio::test]
async fn a_token_made_before_the_membership_is_refused() {
    let s = setup().await;
    let owner = s.fx.account("olivia").await;
    s.fx.member(s.household, owner, "owner").await;
    let accounts = stube_identity::accounts::Accounts::new(s.fx.db().clone());
    let service = pats(&s.fx);
    let request = new(&["files:read"]);
    let role = Some(Role::Member);
    accounts
        .remove_member(s.household, owner, s.account)
        .await
        .unwrap();
    // As when a request that was under way stores it after the removal.
    let late = service
        .create(s.account, s.household, role, &request)
        .await
        .unwrap();
    s.fx.member(s.household, s.account, "member").await;
    let own = service
        .create(s.account, s.household, role, &request)
        .await
        .unwrap();

    for role in [Role::Member, Role::Guest] {
        accounts
            .change_role(s.household, owner, s.account, role)
            .await
            .unwrap();
        assert_unauthenticated(verify(&s.fx, Resource::Api, late.value.as_str()).await);
        verify(&s.fx, Resource::Api, own.value.as_str())
            .await
            .unwrap();
    }
}
