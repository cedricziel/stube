//! `/api/v1/household/invitations` and `/api/v1/invitations/accept`.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

pub mod common;

use common::Fixture;
use common::api::{Api, Response};
use http::{Method, StatusCode, header};
use serde_json::{Value, json};
use stube_identity::api::STEP_UP_MAX_AGE;
use stube_sdk::principal::ClientId;
use stube_sdk::{AccountId, HouseholdId, Principal, Role};

const SCOPES: [&str; 3] = ["openid", "core:read", "core:write"];

/// A household with an owner, an admin and a member, and an outsider
/// with a household of its own.
struct Home {
    id: HouseholdId,
    owner: AccountId,
    admin: AccountId,
    member: AccountId,
    outsider: AccountId,
    elsewhere: HouseholdId,
}

impl Home {
    async fn new(f: &Fixture) -> Self {
        let id = f.household("Home").await;
        let elsewhere = f.household("Elsewhere").await;
        let home = Self {
            id,
            owner: f.account("olga").await,
            admin: f.account("adam").await,
            member: f.account("mia").await,
            outsider: f.account("otto").await,
            elsewhere,
        };
        f.member(id, home.owner, "owner").await;
        f.member(id, home.admin, "admin").await;
        f.member(id, home.member, "member").await;
        f.member(elsewhere, home.outsider, "owner").await;
        home
    }

    fn as_(&self, f: &Fixture, account: AccountId, role: Role) -> Principal {
        f.principal(account, Some((self.id, role)), &SCOPES)
    }

    /// The outsider, signed in to its own household.
    fn outsider(&self, f: &Fixture) -> Principal {
        f.principal(self.outsider, Some((self.elsewhere, Role::Owner)), &SCOPES)
    }
}

async fn invite(api: &Api, by: &Principal, body: Value) -> Response {
    api.send(by, Method::POST, "/household/invitations", Some(body), &[])
        .await
}

/// The token at the end of a created invitation's URL.
fn token(created: &Response) -> String {
    let url = created.body["url"].as_str().unwrap();
    url.rsplit('/').next().unwrap().to_owned()
}

async fn accept(api: &Api, by: &Principal, token: &str) -> Response {
    api.send(
        by,
        Method::POST,
        "/invitations/accept",
        Some(json!({ "token": token })),
        &[],
    )
    .await
}

async fn uses(f: &Fixture, id: &str) -> i32 {
    let mut tx = f.db().instance_tx().await.unwrap();
    let uses = sqlx::query_scalar("SELECT uses FROM core.invitations WHERE id = $1::uuid")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    uses
}

async fn role_of(f: &Fixture, household: HouseholdId, account: AccountId) -> Option<String> {
    let mut tx = f.db().instance_tx().await.unwrap();
    let role = sqlx::query_scalar(
        "SELECT role FROM core.memberships WHERE household_id = $1 AND account_id = $2",
    )
    .bind(household)
    .bind(account)
    .fetch_optional(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    role
}

#[tokio::test]
async fn admin_invites_and_outsider_joins() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let admin = home.as_(&f, home.admin, Role::Admin);

    let created = invite(&api, &admin, json!({"role": "member"})).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    let url = created.body["url"].as_str().unwrap();
    assert!(url.starts_with("https://home.example/invite/"), "{url}");
    assert_eq!(created.body["role"], "member");
    assert_eq!(created.body["uses"], 0);
    assert_eq!(created.body["max_uses"], 1);
    let expires = time::OffsetDateTime::parse(
        created.body["expires_at"].as_str().unwrap(),
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    assert_eq!(expires - f.now(), time::Duration::days(7));

    // The pending list never holds the link.
    let listed = api.get(&admin, "/household/invitations").await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text);
    assert_eq!(listed.body["items"][0]["id"], created.body["id"]);
    assert!(!listed.text.contains(&token(&created)));

    let accepted = accept(&api, &home.outsider(&f), &token(&created)).await;
    assert_eq!(accepted.status, StatusCode::OK, "{}", accepted.text);
    assert_eq!(accepted.body["role"], "member");
    assert_eq!(uses(&f, created.body["id"].as_str().unwrap()).await, 1);
    assert_eq!(
        role_of(&f, home.id, home.outsider).await.as_deref(),
        Some("member")
    );
    // Used up: no longer pending.
    let listed = api.get(&admin, "/household/invitations").await;
    assert_eq!(listed.body["items"], json!([]));
}

#[tokio::test]
async fn only_owners_invite_admins_and_members_cannot_invite() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let admin = home.as_(&f, home.admin, Role::Admin);
    for role in ["owner", "admin"] {
        let refused = invite(&api, &admin, json!({ "role": role })).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{role}");
        assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
    }
    let owner = home.as_(&f, home.owner, Role::Owner);
    let created = invite(&api, &owner, json!({"role": "admin"})).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);

    let member = home.as_(&f, home.member, Role::Member);
    let refused = invite(&api, &member, json!({"role": "guest"})).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    let refused = api.get(&member, "/household/invitations").await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(refused.problem(), "urn:stube:problem:forbidden");

    for body in [
        json!({"role": "member", "expires_in_days": 31}),
        json!({"role": "member", "expires_in_days": 0}),
        json!({"role": "member", "expires_in_days": 365}),
        json!({"role": "member", "max_uses": 0}),
        json!({"role": "member", "max_uses": 70000}),
    ] {
        let refused = invite(&api, &owner, body.clone()).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{body}");
        let pointer = refused.body["errors"][0]["pointer"].as_str().unwrap();
        assert!(body.get(&pointer[1..]).is_some(), "{body}: {pointer}");
    }
}

/// An owner or admin link outlives the sign-in that made it, so a stolen access
/// token must not be enough to make one.
#[tokio::test]
async fn owner_and_admin_invitations_need_a_recent_sign_in() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let owner = home.as_(&f, home.owner, Role::Owner);
    let late = STEP_UP_MAX_AGE + time::Duration::seconds(1);
    let stale = f.signed_in_ago(owner.clone(), late);
    for role in ["owner", "admin"] {
        let refused = invite(&api, &stale, json!({ "role": role })).await;
        assert_eq!(refused.status, StatusCode::UNAUTHORIZED, "{role}");
        assert_eq!(refused.problem(), "urn:stube:problem:step-up-required");
        let challenge = refused.headers[header::WWW_AUTHENTICATE].to_str().unwrap();
        assert!(challenge.contains("max_age=600"), "{challenge}");
        // Another app's token is refused however recent its sign-in is.
        let other = owner.clone().with_client_id(ClientId::new("cl_other"));
        let refused = invite(&api, &other, json!({ "role": role })).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{role}");
    }
    let listed = api.get(&owner, "/household/invitations").await;
    assert_eq!(listed.body["items"], json!([]));

    // Those who may not grant the role are not asked to sign in for it.
    let admin = f.signed_in_ago(home.as_(&f, home.admin, Role::Admin), late);
    let refused = invite(&api, &admin, json!({"role": "owner"})).await;
    assert_eq!(refused.problem(), "urn:stube:problem:forbidden");

    for role in ["member", "guest"] {
        let created = invite(&api, &stale, json!({ "role": role })).await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    }
    let recent = f.signed_in_ago(owner, STEP_UP_MAX_AGE);
    let created = invite(&api, &recent, json!({"role": "owner"})).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
}

#[tokio::test]
async fn expired_and_unknown_tokens_are_indistinguishable() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let owner = home.as_(&f, home.owner, Role::Owner);
    let outsider = home.outsider(&f);

    let expiring = invite(
        &api,
        &owner,
        json!({"role": "member", "expires_in_days": 1}),
    )
    .await;
    let revoked = invite(&api, &owner, json!({"role": "member"})).await;
    let used_up = invite(&api, &owner, json!({"role": "guest"})).await;
    let id = revoked.body["id"].as_str().unwrap();
    let gone = api
        .send(
            &owner,
            Method::DELETE,
            &format!("/household/invitations/{id}"),
            None,
            &[],
        )
        .await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT, "{}", gone.text);
    let stranger = f.account("sam").await;
    let first = accept(
        &api,
        &f.principal(stranger, None, &SCOPES),
        &token(&used_up),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text);
    f.clock.advance(time::Duration::days(1));

    let mut answers = Vec::new();
    for presented in [
        token(&expiring),
        token(&revoked),
        token(&used_up),
        "A".repeat(43),
        "not-a-token".to_owned(),
    ] {
        let refused = accept(&api, &outsider, &presented).await;
        assert_eq!(refused.status, StatusCode::NOT_FOUND, "{}", refused.text);
        assert_eq!(refused.problem(), "urn:stube:problem:not-found");
        answers.push(refused.text);
    }
    // A suspended household admits nobody either.
    let fresh = invite(&api, &owner, json!({"role": "member"})).await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.household_settings (household_id, suspended_at) VALUES ($1, now()) \
         ON CONFLICT (household_id) DO UPDATE SET suspended_at = now()",
    )
    .bind(home.id)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let refused = accept(&api, &outsider, &token(&fresh)).await;
    assert_eq!(refused.status, StatusCode::NOT_FOUND, "{}", refused.text);
    answers.push(refused.text);
    // An existing member learns no more than anyone else.
    let member = home.as_(&f, home.member, Role::Member);
    answers.push(accept(&api, &member, &token(&expiring)).await.text);
    assert!(answers.windows(2).all(|w| w[0] == w[1]), "{answers:?}");
}

#[tokio::test]
async fn retried_accept_counts_once() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let owner = home.as_(&f, home.owner, Role::Owner);
    let created = invite(&api, &owner, json!({"role": "guest", "max_uses": 5})).await;
    let id = created.body["id"].as_str().unwrap();
    let outsider = home.outsider(&f);

    let first = accept(&api, &outsider, &token(&created)).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text);
    // A retry the gateway does not replay (no Idempotency-Key, or a
    // token bound to no household) meets the membership the first made.
    let again = accept(&api, &outsider, &token(&created)).await;
    assert_eq!(again.status, StatusCode::CONFLICT, "{}", again.text);
    assert_eq!(again.problem(), "urn:stube:problem:conflict");
    assert_eq!(uses(&f, id).await, 1);

    // An existing member gains nothing and keeps its role.
    let member = accept(
        &api,
        &home.as_(&f, home.member, Role::Member),
        &token(&created),
    )
    .await;
    assert_eq!(member.status, StatusCode::CONFLICT);
    assert_eq!(uses(&f, id).await, 1);
    assert_eq!(
        role_of(&f, home.id, home.member).await.as_deref(),
        Some("member")
    );
}

#[tokio::test]
async fn revoked_invitation_admits_nobody_and_revoking_again_is_204() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let admin = home.as_(&f, home.admin, Role::Admin);
    let created = invite(&api, &admin, json!({"role": "member"})).await;
    let path = format!(
        "/household/invitations/{}",
        created.body["id"].as_str().unwrap()
    );
    for _ in 0..2 {
        let gone = api.send(&admin, Method::DELETE, &path, None, &[]).await;
        assert_eq!(gone.status, StatusCode::NO_CONTENT, "{}", gone.text);
    }
    let listed = api.get(&admin, "/household/invitations").await;
    assert_eq!(listed.body["items"], json!([]));
    let refused = accept(&api, &home.outsider(&f), &token(&created)).await;
    assert_eq!(refused.status, StatusCode::NOT_FOUND);

    // Another household's admin cannot revoke it.
    let elsewhere = f.principal(home.outsider, Some((home.elsewhere, Role::Owner)), &SCOPES);
    let unknown = api.send(&elsewhere, Method::DELETE, &path, None, &[]).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}
