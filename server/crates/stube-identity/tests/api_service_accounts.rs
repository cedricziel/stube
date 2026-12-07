//! `/api/v1/household/service-accounts`: owners and admins create non-interactive
//! accounts with a secret shown once, rotate it and delete the account.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

pub mod common;

use common::Fixture;
use common::api::{Api, Response};
use http::{Method, StatusCode};
use serde_json::json;
use stube_sdk::{AccountId, HouseholdId, Principal, Role};

const SCOPES: [&str; 3] = ["openid", "core:read", "core:write"];

/// A household with an owner and a member.
struct Home {
    id: HouseholdId,
    owner: AccountId,
    member: AccountId,
}

impl Home {
    async fn new(f: &Fixture) -> Self {
        let id = f.household("Home").await;
        let home = Self {
            id,
            owner: f.account("olga").await,
            member: f.account("mia").await,
        };
        f.member(id, home.owner, "owner").await;
        f.member(id, home.member, "member").await;
        home
    }

    fn as_(&self, f: &Fixture, account: AccountId, role: Role) -> Principal {
        f.principal(account, Some((self.id, role)), &SCOPES)
    }
}

async fn create(api: &Api, by: &Principal, key: &str) -> Response {
    api.send(
        by,
        Method::POST,
        "/household/service-accounts",
        Some(json!({"role": "member"})),
        &[("idempotency-key", key)],
    )
    .await
}

/// How many service accounts `household` has.
async fn service_accounts(f: &Fixture, household: HouseholdId) -> i64 {
    let mut tx = f.db().instance_tx().await.unwrap();
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM core.accounts a JOIN core.memberships m ON m.account_id = a.id \
         WHERE m.household_id = $1 AND a.kind = 'service'",
    )
    .bind(household)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    count
}

#[tokio::test]
async fn retried_create_returns_same_secret() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let owner = home.as_(&f, home.owner, Role::Owner);

    let first = create(&api, &owner, "create-1").await;
    let retried = create(&api, &owner, "create-1").await;

    assert_eq!(first.status, StatusCode::CREATED, "{}", first.text);
    assert_eq!(retried.status, StatusCode::CREATED, "{}", retried.text);
    assert_eq!(first.body, retried.body);
    assert!(
        first.body["client_secret"]
            .as_str()
            .unwrap()
            .starts_with("stube_cs_")
    );
    assert_eq!(service_accounts(&f, home.id).await, 1);
}

#[tokio::test]
async fn rotate_and_delete() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let owner = home.as_(&f, home.owner, Role::Owner);
    let created = create(&api, &owner, "create-1").await;
    let id = created.body["id"].as_str().unwrap();
    let path = format!("/household/service-accounts/{id}/secret");

    let rotated: Response = api
        .send(
            &owner,
            Method::POST,
            &path,
            None,
            &[("idempotency-key", "rotate-1")],
        )
        .await;
    assert_eq!(rotated.status, StatusCode::OK, "{}", rotated.text);
    assert_eq!(rotated.body["client_id"], created.body["client_id"]);
    assert_ne!(rotated.body["client_secret"], created.body["client_secret"]);

    let deleted: Response = api
        .send(
            &owner,
            Method::DELETE,
            &format!("/household/service-accounts/{id}"),
            None,
            &[],
        )
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.text);
    assert_eq!(service_accounts(&f, home.id).await, 0);
}

#[tokio::test]
async fn member_is_403() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let member = home.as_(&f, home.member, Role::Member);

    let refused = create(&api, &member, "member-1").await;

    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
    assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
    assert_eq!(service_accounts(&f, home.id).await, 0);
}

/// The role a created service account carries.
#[tokio::test]
async fn only_member_or_guest_roles() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let owner = home.as_(&f, home.owner, Role::Owner);

    let refused: Response = api
        .send(
            &owner,
            Method::POST,
            "/household/service-accounts",
            Some(json!({"role": "owner"})),
            &[],
        )
        .await;

    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.text);
    assert_eq!(refused.problem(), "urn:stube:problem:validation");
    assert_eq!(refused.body["errors"][0]["pointer"], "/role");
}
