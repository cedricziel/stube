//! `/api/v1/households` and `/api/v1/household`: the current household and
//! its members.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

pub mod common;

use common::Fixture;
use common::oauth::{Browser, TOOL, TOOL_REDIRECT, code_for, dynamic_client, exchange, refresh};
use http::{Method, StatusCode};
use serde_json::json;
use stube_identity::config::HouseholdCreation;
use stube_sdk::principal::{ClientId, Jti, PrincipalKind, Scopes};
use stube_sdk::{AccountId, HouseholdId, Principal, Role};

const SCOPES: [&str; 3] = ["openid", "core:read", "core:write"];

async fn set_email(f: &Fixture, account: AccountId, email: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET email = $2 WHERE id = $1")
        .bind(account)
        .bind(email)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn make_instance_admin(f: &Fixture, account: AccountId) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET instance_admin = true WHERE id = $1")
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// A household with an owner, an admin, a member and a guest.
struct Home {
    id: HouseholdId,
    owner: AccountId,
    admin: AccountId,
    member: AccountId,
    guest: AccountId,
}

impl Home {
    async fn new(f: &Fixture) -> Self {
        let id = f.household("Home").await;
        let home = Self {
            id,
            owner: f.account("olga").await,
            admin: f.account("adam").await,
            member: f.account("mia").await,
            guest: f.account("gus").await,
        };
        for (account, role) in [
            (home.owner, "owner"),
            (home.admin, "admin"),
            (home.member, "member"),
            (home.guest, "guest"),
        ] {
            f.member(id, account, role).await;
            set_email(f, account, &format!("{account}@example.org")).await;
        }
        home
    }

    fn as_(&self, f: &Fixture, account: AccountId, role: Role) -> Principal {
        f.principal(account, Some((self.id, role)), &SCOPES)
    }
}

#[tokio::test]
async fn non_admin_cannot_create_household_when_admins_only() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let home = Home::new(&f).await;
    let owner = home.as_(&f, home.owner, Role::Owner);

    let refused = api
        .send(
            &owner,
            Method::POST,
            "/households",
            Some(json!({"name": "Cabin"})),
            &[],
        )
        .await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
    assert_eq!(refused.problem(), "urn:stube:problem:forbidden");

    // An admin account's household token is not enough: creating needs a
    // token that carries `instance:admin`.
    make_instance_admin(&f, home.owner).await;
    let household_token = api
        .send(
            &owner,
            Method::POST,
            "/households",
            Some(json!({"name": "Cabin"})),
            &[],
        )
        .await;
    assert_eq!(household_token.status, StatusCode::FORBIDDEN);
    let admin = Principal::mint(
        PrincipalKind::User,
        Jti::new("admin"),
        ["openid", "instance:admin"].into_iter().collect::<Scopes>(),
    )
    .with_account_id(home.owner)
    .with_client_id(ClientId::new("stube-web"))
    .with_auth_time(f.now());
    let created = api
        .send(
            &admin,
            Method::POST,
            "/households",
            Some(json!({"name": " Cabin "})),
            &[],
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    assert_eq!(created.body["name"], "Cabin");
    let id = created.body["id"].as_str().unwrap().to_owned();
    let mine = api.get(&owner, "/me/households").await;
    let cabin = mine.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["id"] == id.as_str())
        .unwrap()
        .clone();
    assert_eq!(cabin["role"], "owner");

    let blank = api
        .send(
            &admin,
            Method::POST,
            "/households",
            Some(json!({"name": " "})),
            &[],
        )
        .await;
    assert_eq!(blank.status, StatusCode::BAD_REQUEST);
    assert_eq!(blank.body["errors"][0]["pointer"], "/name");

    // With `household_creation = anyone` every person may create one.
    let open = f
        .api_from(
            f.api_services()
                .with_household_creation(HouseholdCreation::Anyone),
        )
        .await;
    let member = home.as_(&f, home.member, Role::Member);
    let anyone = open
        .send(
            &member,
            Method::POST,
            "/households",
            Some(json!({"name": "Flat"})),
            &[],
        )
        .await;
    assert_eq!(anyone.status, StatusCode::CREATED, "{}", anyone.text);
}

#[tokio::test]
async fn owner_renames_with_etag_and_member_cannot() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let home = Home::new(&f).await;
    let owner = home.as_(&f, home.owner, Role::Owner);
    let read = api.get(&owner, "/household").await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.text);
    assert_eq!(read.body["id"], home.id.to_string());
    assert_eq!(read.body["name"], "Home");
    let etag = read.headers["etag"].to_str().unwrap().to_owned();

    let member = home.as_(&f, home.member, Role::Member);
    let refused = api
        .send(
            &member,
            Method::PATCH,
            "/household",
            Some(json!({"name": "Mine"})),
            &[("if-match", &etag)],
        )
        .await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(refused.problem(), "urn:stube:problem:forbidden");

    let renamed = api
        .send(
            &owner,
            Method::PATCH,
            "/household",
            Some(json!({"name": "Our home"})),
            &[("if-match", &etag)],
        )
        .await;
    assert_eq!(renamed.status, StatusCode::OK, "{}", renamed.text);
    assert_eq!(renamed.body["name"], "Our home");
    assert_ne!(renamed.headers["etag"].to_str().unwrap(), etag);
    let stale = api
        .send(
            &owner,
            Method::PATCH,
            "/household",
            Some(json!({"name": "Again"})),
            &[("if-match", &etag)],
        )
        .await;
    assert_eq!(stale.status, StatusCode::PRECONDITION_FAILED);
    for headers in [&[][..], &[("if-match", "*")][..]] {
        let blind = api
            .send(
                &owner,
                Method::PATCH,
                "/household",
                Some(json!({"name": "Again"})),
                headers,
            )
            .await;
        assert_eq!(blind.status, StatusCode::PRECONDITION_FAILED, "{headers:?}");
    }
}

#[tokio::test]
async fn deleted_household_tokens_rejected() {
    let f = Fixture::new().await;
    dynamic_client(&f).await;
    let home = Home::new(&f).await;
    let mut browser = Browser::new(&f);
    browser.sign_in(&f, home.member).await;
    let router = f.token_endpoint().await;
    let code = code_for(
        &browser,
        TOOL,
        TOOL_REDIRECT,
        "core:read offline_access",
        home.id,
        &[],
    )
    .await;
    let tokens = exchange(&router, TOOL, TOOL_REDIRECT, &code).await;
    assert_eq!(tokens.status, StatusCode::OK, "{:?}", tokens.body);
    let api = f.api().await;

    let admin = home.as_(&f, home.admin, Role::Admin);
    let refused = api
        .send(&admin, Method::DELETE, "/household", None, &[])
        .await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    let stale = Principal::clone(&home.as_(&f, home.owner, Role::Owner));
    f.clock.advance(time::Duration::minutes(11));
    let stale_delete = api
        .send(&stale, Method::DELETE, "/household", None, &[])
        .await;
    assert_eq!(stale_delete.status, StatusCode::UNAUTHORIZED);
    assert_eq!(stale_delete.problem(), "urn:stube:problem:step-up-required");

    let owner = home.as_(&f, home.owner, Role::Owner);
    let deleted = api
        .send(&owner, Method::DELETE, "/household", None, &[])
        .await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.text);

    // The family's sid is revoked, so its access tokens stop at once, and
    // the refresh token no longer works.
    let mut tx = f.db().instance_tx().await.unwrap();
    let (revoked, deleted_at): (i64, bool) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM core.revoked_sids r \
                  JOIN core.refresh_families fam ON fam.id = r.sid \
                  WHERE fam.household_id = $1 AND fam.revoked_at IS NOT NULL), \
                (SELECT deleted_at IS NOT NULL FROM core.households WHERE id = $1)",
    )
    .bind(home.id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(revoked, 1);
    assert!(deleted_at);
    let again = refresh(&router, TOOL, &tokens.str("refresh_token")).await;
    assert_eq!(again.error(), Some("invalid_grant"));
    assert_eq!(
        api.get(&owner, "/household").await.status,
        StatusCode::NOT_FOUND
    );
}
