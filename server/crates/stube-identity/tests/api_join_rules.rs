//! `/api/v1/household/join-rules`: owners and admins propose rules, which stay `pending`
//! until an instance admin approves them.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

pub mod common;

use common::Fixture;
use common::api::{Api, Response};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use stube_sdk::{AccountId, HouseholdId, Principal, Role};
use uuid::Uuid;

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

/// An upstream provider; `trusted` decides whether a rule may name it.
async fn provider(f: &Fixture, display_name: &str, trusted: bool) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.identity_providers \
           (id, slug, display_name, issuer, client_id, enabled, allow_account_creation, \
            trusted_for_auto_join) \
         VALUES ($1, $2, $3, $4, 'client', true, true, $5)",
    )
    .bind(id)
    .bind(display_name.to_lowercase())
    .bind(display_name)
    .bind(format!("https://{}.example", display_name.to_lowercase()))
    .bind(trusted)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn create(api: &Api, by: &Principal, body: Value) -> Response {
    api.send(by, Method::POST, "/household/join-rules", Some(body), &[])
        .await
}

#[tokio::test]
async fn new_rule_is_pending() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let owner = home.as_(&f, home.owner, Role::Owner);
    let provider = provider(&f, "Family", true).await;

    let created = create(
        &api,
        &owner,
        json!({
            "provider_id": provider,
            "match_kind": "email_domain",
            "value": "family.example",
            "role": "member",
        }),
    )
    .await;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    assert_eq!(created.body["status"], "pending");
    assert_eq!(created.body["match_kind"], "email_domain");
    assert_eq!(created.body["role"], "member");
    assert!(created.body["id"].is_string());

    let listed: Response = api.get(&owner, "/household/join-rules").await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text);
    assert_eq!(listed.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(listed.body["items"][0]["id"], created.body["id"]);
    assert_eq!(listed.body["providers"][0]["id"], provider.to_string());
    assert_eq!(listed.body["providers"][0]["display_name"], "Family");
}

#[tokio::test]
async fn untrusted_provider_is_validation() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let owner = home.as_(&f, home.owner, Role::Owner);
    let provider = provider(&f, "Untrusted", false).await;

    let refused = create(
        &api,
        &owner,
        json!({
            "provider_id": provider,
            "match_kind": "claim",
            "claim": "groups",
            "value": "family",
            "role": "guest",
        }),
    )
    .await;

    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.text);
    assert_eq!(refused.problem(), "urn:stube:problem:validation");
    assert_eq!(refused.body["errors"][0]["pointer"], "/provider_id");
}

#[tokio::test]
async fn member_is_403() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let member = home.as_(&f, home.member, Role::Member);
    let provider = provider(&f, "Family", true).await;

    let refused = create(
        &api,
        &member,
        json!({
            "provider_id": provider,
            "match_kind": "email_domain",
            "value": "family.example",
            "role": "member",
        }),
    )
    .await;

    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
    assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
    assert_eq!(
        api.get(&member, "/household/join-rules").await.status,
        StatusCode::FORBIDDEN
    );
}
