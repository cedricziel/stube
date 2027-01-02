//! `/api/v1/households` and `/api/v1/household`: the current household and
//! its members.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

pub mod common;

use common::Fixture;
use common::api::Api;
use common::oauth::{
    Browser, TOOL, TOOL_REDIRECT, TokenAnswer, code_for, dynamic_client, exchange, params, refresh,
};
use http::{Method, StatusCode};
use serde_json::json;
use stube_db::households::Households;
use stube_identity::accounts::AccountError;
use stube_identity::api::STEP_UP_MAX_AGE;
use stube_identity::config::HouseholdCreation;
use stube_identity::household::HouseholdStore;
use stube_identity::invitations::Invitations;
use stube_identity::oauth::clients::{APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, Clients};
use stube_identity::service_accounts::ServiceAccounts;
use stube_identity::tokens::app_passwords::{AppPasswords, NewAppPassword};
use stube_identity::tokens::pat::{NewPersonalToken, PersonalAccessTokens};
use stube_identity::tokens::verify::Resource;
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

/// A refresh family of `account` bound to `household`.
async fn family(f: &Fixture, account: AccountId, household: HouseholdId) -> uuid::Uuid {
    let id = uuid::Uuid::now_v7();
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.refresh_families (id, client_id, account_id, household_id, resource, \
           scopes, auth_time, created_at, absolute_expires_at) \
         VALUES ($1, $2, $3, $4, 'api', '{core:read}', now(), now(), now() + interval '90 days')",
    )
    .bind(id)
    .bind(APP_CLIENT_ID)
    .bind(account)
    .bind(household)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn sid_revoked(f: &Fixture, sid: uuid::Uuid) -> bool {
    let mut tx = f.db().instance_tx().await.unwrap();
    let revoked = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.revoked_sids WHERE sid = $1) \
           AND EXISTS (SELECT 1 FROM core.refresh_families WHERE id = $1 \
             AND revoked_at IS NOT NULL)",
    )
    .bind(sid)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    revoked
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
    assert!(
        f.token_verifier(Resource::Api)
            .verify(&tokens.str("access_token"))
            .await
            .is_ok()
    );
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

#[tokio::test]
async fn members_openapi_matches_wire() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let home = Home::new(&f).await;
    let admin = home.as_(&f, home.admin, Role::Admin);
    let wire = api.get(&admin, "/household/members").await;
    assert_eq!(wire.status, StatusCode::OK, "{}", wire.text);

    let handle = stube_identity::api::ApiHandle::default();
    let route = stube_identity::api::routes(&handle)
        .into_iter()
        .find(|route| route.method == Method::GET && route.path == "/household/members")
        .expect("GET /household/members is contributed");
    let operation = serde_json::to_value(&route.op).unwrap();
    let components = serde_json::to_value(&route.components).unwrap();
    let schemas = &components["schemas"];

    assert_eq!(
        operation["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/HouseholdMembers"
    );
    let keys = |object: &serde_json::Value| -> Vec<String> {
        let mut keys: Vec<String> = object.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    };
    let sorted = |names: &serde_json::Value| -> Vec<String> {
        let mut names: Vec<String> = names
            .as_array()
            .unwrap()
            .iter()
            .map(|name| name.as_str().unwrap().to_owned())
            .collect();
        names.sort();
        names
    };
    let list = &schemas["HouseholdMembers"];
    assert_eq!(keys(&list["properties"]), keys(&wire.body));
    assert_eq!(sorted(&list["required"]), keys(&wire.body));
    assert_eq!(
        list["properties"]["items"]["items"]["$ref"],
        "#/components/schemas/HouseholdMember"
    );
    assert!(wire.body["next_cursor"].is_null());

    let member = &schemas["HouseholdMember"];
    let item = &wire.body["items"][0];
    assert_eq!(keys(&member["properties"]), keys(item));
    // `kind` is always sent, but newer clients also read lists of servers without it.
    let mut required = sorted(&member["required"]);
    required.push("kind".to_owned());
    required.sort();
    assert_eq!(required, keys(item));
    // The address is there for those who manage members and null, but still there, for the rest.
    let guest = home.as_(&f, home.guest, Role::Guest);
    let hidden = api.get(&guest, "/household/members").await;
    let hidden_item = &hidden.body["items"][0];
    assert!(hidden_item["email"].is_null(), "{}", hidden.text);
    assert_eq!(keys(hidden_item), keys(item));
    assert_eq!(
        member["properties"]["email"]["type"],
        json!(["string", "null"])
    );
}

#[tokio::test]
async fn member_sees_no_emails() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let home = Home::new(&f).await;

    let guest = home.as_(&f, home.guest, Role::Guest);
    let listed = api.get(&guest, "/household/members").await;
    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text);
    let items = listed.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 4);
    assert!(
        items.iter().all(|m| m["email"].is_null()),
        "{}",
        listed.text
    );
    assert!(!listed.text.contains("@example.org"));
    let olga = items.iter().find(|m| m["username"] == "olga").unwrap();
    assert_eq!(olga["id"], home.owner.to_string());
    assert_eq!(olga["display_name"], "olga");
    assert_eq!(olga["role"], "owner");

    let admin = home.as_(&f, home.admin, Role::Admin);
    let listed = api.get(&admin, "/household/members").await;
    let items = listed.body["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .all(|m| m["email"] == format!("{}@example.org", m["id"].as_str().unwrap())),
        "{}",
        listed.text
    );
}

#[tokio::test]
async fn admin_cannot_grant_admin_is_403() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let home = Home::new(&f).await;
    let admin = home.as_(&f, home.admin, Role::Admin);
    let owner = home.as_(&f, home.owner, Role::Owner);
    let member = home.as_(&f, home.member, Role::Member);
    let patch = |who: &Principal, target: AccountId, role: &str| {
        let (api, who, role) = (api.clone(), who.clone(), role.to_owned());
        async move {
            api.send(
                &who,
                Method::PATCH,
                &format!("/household/members/{target}"),
                Some(json!({ "role": role })),
                &[],
            )
            .await
        }
    };

    for role in ["admin", "owner"] {
        let refused = patch(&admin, home.member, role).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
        assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
    }
    let by_member = patch(&member, home.guest, "member").await;
    assert_eq!(by_member.status, StatusCode::FORBIDDEN);

    let demoted = patch(&admin, home.member, "guest").await;
    assert_eq!(demoted.status, StatusCode::OK, "{}", demoted.text);
    assert_eq!(demoted.body["role"], "guest");
    let promoted = patch(&owner, home.member, "admin").await;
    assert_eq!(promoted.status, StatusCode::OK, "{}", promoted.text);
    assert_eq!(promoted.body["role"], "admin");

    let stranger = f.account("stranger").await;
    let unknown = patch(&owner, stranger, "member").await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    let last_owner = patch(&owner, home.owner, "admin").await;
    assert_eq!(last_owner.status, StatusCode::CONFLICT);
    assert_eq!(last_owner.problem(), "urn:stube:problem:conflict");
    let bad = patch(&owner, home.guest, "boss").await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);

    // Removal: admins remove guests, members only themselves, the last
    // owner never leaves.
    let remove = |who: &Principal, target: AccountId| {
        let (api, who) = (api.clone(), who.clone());
        async move {
            api.send(
                &who,
                Method::DELETE,
                &format!("/household/members/{target}"),
                None,
                &[],
            )
            .await
        }
    };
    let guest = home.as_(&f, home.guest, Role::Guest);
    assert_eq!(
        remove(&guest, home.owner).await.status,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        remove(&owner, home.owner).await.status,
        StatusCode::CONFLICT
    );
    // The guest's token families bound to this household end with the
    // membership; one bound to another household stays.
    let elsewhere = f.household("Elsewhere").await;
    f.member(elsewhere, home.guest, "member").await;
    let here = family(&f, home.guest, home.id).await;
    let there = family(&f, home.guest, elsewhere).await;
    assert_eq!(
        remove(&admin, home.guest).await.status,
        StatusCode::NO_CONTENT
    );
    assert!(sid_revoked(&f, here).await);
    assert!(!sid_revoked(&f, there).await);
    let left = remove(&admin, home.admin).await;
    assert_eq!(left.status, StatusCode::NO_CONTENT, "{}", left.text);
    let listed = api.get(&owner, "/household/members").await;
    assert_eq!(listed.body["items"].as_array().unwrap().len(), 2);
}

/// Rights as owner or admin outlive the sign-in that gave them, so a stolen access
/// token must not be enough to promote the member it invited.
#[tokio::test]
async fn promotion_to_owner_or_admin_needs_a_recent_sign_in() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let patch = async |who: &Principal, target: AccountId, role: &str| {
        let path = format!("/household/members/{target}");
        let body = Some(json!({ "role": role }));
        api.send(who, Method::PATCH, &path, body, &[]).await
    };
    let owner = home.as_(&f, home.owner, Role::Owner);
    let late = STEP_UP_MAX_AGE + time::Duration::seconds(1);
    let stale = f.signed_in_ago(owner.clone(), late);
    let other = owner.clone().with_client_id(ClientId::new("cl_other"));
    for (target, before, role) in [
        (home.guest, "guest", "admin"),
        (home.member, "member", "admin"),
        (home.member, "member", "owner"),
        (home.admin, "admin", "owner"),
    ] {
        let refused = patch(&stale, target, role).await;
        assert_eq!(
            refused.status,
            StatusCode::UNAUTHORIZED,
            "{before} to {role}"
        );
        assert_eq!(refused.problem(), "urn:stube:problem:step-up-required");
        let challenge = refused.headers["www-authenticate"].to_str().unwrap();
        assert!(challenge.contains("max_age=600"), "{challenge}");
        // Another app's token is refused however recent its sign-in is.
        let refused = patch(&other, target, role).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{before} to {role}");
        assert_eq!(role_in(&f, home.id, target).await, before);
    }

    // Those who may not grant the role are not asked to sign in for it.
    let admin = f.signed_in_ago(home.as_(&f, home.admin, Role::Admin), late);
    let refused = patch(&admin, home.member, "admin").await;
    assert_eq!(refused.problem(), "urn:stube:problem:forbidden");

    let recent = f.signed_in_ago(owner, STEP_UP_MAX_AGE);
    let promoted = patch(&recent, home.member, "owner").await;
    assert_eq!(promoted.status, StatusCode::OK, "{}", promoted.text);

    // What gives no such right asks for nothing: the same role, and less of one.
    for (target, role) in [
        (home.member, "owner"),
        (home.member, "admin"),
        (home.member, "admin"),
        (home.member, "guest"),
        (home.guest, "member"),
    ] {
        let changed = patch(&stale, target, role).await;
        assert_eq!(changed.status, StatusCode::OK, "{role}: {}", changed.text);
    }
}

#[tokio::test]
async fn instance_admin_token_is_household_required() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let home = Home::new(&f).await;
    make_instance_admin(&f, home.owner).await;
    let admin = Principal::mint(
        PrincipalKind::User,
        Jti::new("admin"),
        ["openid", "instance:admin"].into_iter().collect::<Scopes>(),
    )
    .with_account_id(home.owner)
    .with_client_id(ClientId::new("stube-web"))
    .with_auth_time(f.now());

    for (method, path) in [
        (Method::GET, "/household"),
        (Method::GET, "/household/members"),
        (Method::DELETE, "/household"),
    ] {
        let refused = api.send(&admin, method, path, None, &[]).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{path}");
        assert_eq!(
            refused.problem(),
            "urn:stube:problem:household-required",
            "{path}"
        );
    }
}

/// An entry of the recovery audit: `issued_by` issued a link for `account`.
async fn recovery_entry(f: &Fixture, account: AccountId, issued_by: AccountId) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.recovery_audit (id, account_id, issued_by, issued_at) \
         VALUES ($1, $2, $3, now())",
    )
    .bind(uuid::Uuid::now_v7())
    .bind(account)
    .bind(issued_by)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn owner_sees_recovery_audit() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let owner = home.as_(&f, home.owner, Role::Owner);
    recovery_entry(&f, home.member, home.owner).await;

    let listed = api.get(&owner, "/household/audit/recoveries").await;

    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text);
    let items = listed.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", listed.text);
    assert_eq!(items[0]["account"]["display_name"], "mia");
    assert_eq!(items[0]["issued_by"]["display_name"], "olga");
    assert!(items[0]["used_at"].is_null());
    assert!(items[0]["issued_at"].is_string());
}

#[tokio::test]
async fn owner_sees_a_link_made_on_the_server_host() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let owner = home.as_(&f, home.owner, Role::Owner);
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.recovery_audit (id, account_id, issued_by, issued_at) \
         VALUES ($1, $2, NULL, now())",
    )
    .bind(uuid::Uuid::now_v7())
    .bind(home.member)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let listed = api.get(&owner, "/household/audit/recoveries").await;

    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text);
    let items = listed.body["items"].as_array().unwrap();
    assert!(items[0]["issued_by"].is_null(), "{}", listed.text);
}

#[tokio::test]
async fn member_cannot_read_recovery_audit() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let member = home.as_(&f, home.member, Role::Member);
    recovery_entry(&f, home.member, home.owner).await;

    let refused = api.get(&member, "/household/audit/recoveries").await;

    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
    assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
}

/// A service account in `household` with `role`, inserted directly.
async fn service_account(f: &Fixture, household: HouseholdId, role: &str) -> AccountId {
    let id = AccountId::new();
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'service', $2, $2, now())",
    )
    .bind(id)
    .bind(format!("service-{}", id.uuid().simple()))
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, $3, now())",
    )
    .bind(household)
    .bind(id)
    .bind(role)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn role_in(f: &Fixture, household: HouseholdId, account: AccountId) -> String {
    let mut tx = f.db().instance_tx().await.unwrap();
    let role = sqlx::query_scalar(
        "SELECT role FROM core.memberships WHERE household_id = $1 AND account_id = $2",
    )
    .bind(household)
    .bind(account)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    role
}

#[tokio::test]
async fn owner_cannot_promote_a_service_account() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let owner = home.as_(&f, home.owner, Role::Owner);
    let created = api
        .send(
            &owner,
            Method::POST,
            "/household/service-accounts",
            Some(json!({"role": "member"})),
            &[],
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.text);
    let service = created.body["id"].as_str().unwrap();

    for role in ["admin", "owner"] {
        let refused = api
            .send(
                &owner,
                Method::PATCH,
                &format!("/household/members/{service}"),
                Some(json!({"role": role})),
                &[],
            )
            .await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
    }
    let changed = api
        .send(
            &owner,
            Method::PATCH,
            &format!("/household/members/{service}"),
            Some(json!({"role": "guest"})),
            &[],
        )
        .await;
    assert_eq!(changed.status, StatusCode::OK, "{}", changed.text);
}

#[tokio::test]
async fn service_owner_does_not_count_for_owner_continuity() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let owner = home.as_(&f, home.owner, Role::Owner);
    let service = service_account(&f, home.id, "owner").await;

    let demoted = api
        .send(
            &owner,
            Method::PATCH,
            &format!("/household/members/{}", home.owner),
            Some(json!({"role": "member"})),
            &[],
        )
        .await;

    assert_eq!(demoted.status, StatusCode::CONFLICT, "{}", demoted.text);
    assert_eq!(demoted.problem(), "urn:stube:problem:conflict");
    assert_eq!(role_in(&f, home.id, home.owner).await, "owner");
    assert_eq!(role_in(&f, home.id, service).await, "owner");
}

#[tokio::test]
async fn former_member_keeps_recovery_audit() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let owner = home.as_(&f, home.owner, Role::Owner);
    recovery_entry(&f, home.member, home.owner).await;
    let removed = api
        .send(
            &owner,
            Method::DELETE,
            &format!("/household/members/{}", home.member),
            None,
            &[],
        )
        .await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT, "{}", removed.text);

    let listed = api.get(&owner, "/household/audit/recoveries").await;

    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text);
    let items = listed.body["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{}", listed.text);
    assert_eq!(items[0]["account"]["display_name"], "mia");
}

/// The `id`s and `display_name`s a list of former members holds.
fn names(body: &serde_json::Value) -> Vec<&str> {
    body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["display_name"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn owner_lists_those_who_left_or_were_removed() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let accounts = stube_identity::accounts::Accounts::new(f.db().clone());
    accounts
        .remove_member(home.id, home.member, home.member)
        .await
        .unwrap();
    accounts
        .remove_member(home.id, home.owner, home.guest)
        .await
        .unwrap();
    // One who came back is a member again, one who declined never was one, and one who
    // deleted the account is gone.
    let back = f.account("bea").await;
    let declined = f.account("dan").await;
    let deleted = f.account("eve").await;
    for account in [back, deleted] {
        f.member(home.id, account, "member").await;
        accounts
            .remove_member(home.id, account, account)
            .await
            .unwrap();
    }
    f.member(home.id, back, "member").await;
    accounts.delete(deleted).await.unwrap();
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.join_blocks (household_id, account_id, reason) \
         VALUES ($1, $2, 'declined')",
    )
    .bind(home.id)
    .bind(declined)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let owner = home.as_(&f, home.owner, Role::Owner);

    let listed = api.get(&owner, "/household/former-members").await;

    assert_eq!(listed.status, StatusCode::OK, "{}", listed.text);
    assert_eq!(names(&listed.body), ["gus", "mia"]);
    assert_eq!(listed.body["items"][1]["id"], home.member.to_string());
    let mut keys: Vec<&String> = listed.body["items"][0]
        .as_object()
        .unwrap()
        .keys()
        .collect();
    keys.sort();
    assert_eq!(keys, ["display_name", "id"]);
    assert!(listed.body["next_cursor"].is_null());
}

#[tokio::test]
async fn only_an_owner_lists_former_members() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    for (account, role) in [
        (home.admin, Role::Admin),
        (home.member, Role::Member),
        (home.guest, Role::Guest),
    ] {
        let caller = home.as_(&f, account, role);

        let refused = api.get(&caller, "/household/former-members").await;

        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{role:?}");
        assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
    }
}

/// The backup may hold a settings row or none yet; either way an old tag stays stale.
#[tokio::test]
async fn a_household_tag_from_before_a_restore_is_412_after_it() {
    for restored in [
        "DELETE FROM core.household_settings",
        "UPDATE core.household_settings SET version = 1",
    ] {
        let f = Fixture::new().await;
        let api = f.api().await;
        let home = Home::new(&f).await;
        let owner = home.as_(&f, home.owner, Role::Owner);
        let rename = async |tag: &str, name: &str| {
            let body = Some(json!({"name": name}));
            api.send(
                &owner,
                Method::PATCH,
                "/household",
                body,
                &[("if-match", tag)],
            )
            .await
        };
        let held = rename("\"1\"", "After the backup").await.headers["etag"]
            .to_str()
            .unwrap()
            .to_owned();

        let admin = sqlx::PgPool::connect(f.test_db.admin_url()).await.unwrap();
        let mut admin = admin.acquire().await.unwrap();
        sqlx::query(restored).execute(&mut *admin).await.unwrap();
        stube_db::versions::record_floor(&mut admin).await.unwrap();
        stube_db::versions::raise_floor(f.test_db.db())
            .await
            .unwrap();

        assert_eq!(rename("\"1\"", "Since").await.status, StatusCode::OK);
        let stale = rename(&held, "Old client").await;
        assert_eq!(stale.status, StatusCode::PRECONDITION_FAILED, "{restored}");
    }
}

const HOME: &str = "https://home.example";
const SCOPE: &str = "openid core:read";
const OFF: &str = "openid core:read offline_access";
const CLIENT: (&str, &str) = (APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT);

fn invites(f: &Fixture) -> Invitations {
    Invitations::new(f.db().clone(), HOME.parse().unwrap(), f.clock.clone())
}
async fn delete_home(f: &Fixture, api: &Api, home: &Home) {
    let owner = home.as_(f, home.owner, Role::Owner);
    let answer = api.send(&owner, Method::DELETE, "/household", None, &[]);
    let deleted = answer.await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT, "{}", deleted.text);
}
async fn tokens(f: &Fixture, browser: &Browser, home: HouseholdId) -> (axum::Router, TokenAnswer) {
    let router = f.token_endpoint().await;
    let code = code_for(browser, CLIENT.0, CLIENT.1, SCOPE, home, &[]).await;
    let tokens = exchange(&router, CLIENT.0, CLIENT.1, &code).await;
    assert_eq!(tokens.status, StatusCode::OK, "{:?}", tokens.body);
    (router, tokens)
}
async fn secret_ok(f: &Fixture, client: &str, secret: &str) -> bool {
    let clients = Clients::new(f.db().clone(), f.clock.clone());
    clients.verify_secret(client, secret).await.unwrap()
}
async fn link_revoked(f: &Fixture, link: uuid::Uuid) -> bool {
    let mut tx = f.db().instance_tx().await.unwrap();
    let q = sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM core.share_links WHERE id = $1");
    let revoked: bool = q.bind(link).fetch_one(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    revoked
}

/// Lets the wait before an undo pass, for every household that is deleted.
async fn wait_for_undo(f: &Fixture) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.households SET deleted_at = deleted_at - interval '5 minutes'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

const INSERT_LINK: &str = "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
     token_hash, expires_at, created_by) \
     VALUES ($1, $2, 'files/folder', gen_random_uuid(), 'viewer', \
     uuid_send(gen_random_uuid()), now() + interval '1 day', $3)";

/// One of each credential that `account` can hold for a household.
struct Ways {
    home: HouseholdId,
    username: String,
    app_password: String,
    token: String,
    invitation: String,
    link: uuid::Uuid,
    family: uuid::Uuid,
}

impl Ways {
    async fn open(f: &Fixture, home: HouseholdId, account: AccountId) -> Self {
        let db = f.db().clone();
        let req = NewAppPassword {
            name: "laptop",
            scopes: &["files:read"],
        };
        let passwords = AppPasswords::new(db.clone(), f.clock.clone());
        let app = passwords.create(account, home, &req).await.unwrap();
        let req = NewPersonalToken {
            name: "b",
            scopes: &["files:read"],
            expires_in_days: None,
        };
        let pats = PersonalAccessTokens::new(db.clone(), f.clock.clone());
        let pat = pats.create(account, home, Some(Role::Member), &req);
        let pat = pat.await.unwrap();
        let invitations = invites(f);
        let invite = invitations.create(home, account, Role::Member, 7, 1);
        let invite = invite.await.unwrap().url;
        let invite = invite.rsplit('/').next().unwrap().to_owned();
        let link = uuid::Uuid::now_v7();
        let family = family(f, account, home).await;
        let mut tx = db.instance_tx().await.unwrap();
        let q = sqlx::query_scalar("SELECT username FROM core.accounts WHERE id = $1");
        let username: String = q.bind(account).fetch_one(tx.conn()).await.unwrap();
        let q = sqlx::query(INSERT_LINK)
            .bind(link)
            .bind(home)
            .bind(account.uuid());
        q.execute(tx.conn()).await.unwrap();
        let sql = "INSERT INTO core.device_setups (account_id, household_id, token_hash, name, apps, replaces, created_at, expires_at, session_id) VALUES ($1, $2, uuid_send(gen_random_uuid()), 'phone', '{files}', '{}', now(), now() + interval '1 day', gen_random_uuid())";
        let q = sqlx::query(sql).bind(account).bind(home);
        q.execute(tx.conn()).await.unwrap();
        let sql = "INSERT INTO core.consent_grants (account_id, client_id, household_id, resource, scopes, updated_at) VALUES ($1, $2, $3, 'api', '{core:read}', now())";
        let q = sqlx::query(sql);
        let q = q.bind(account).bind(APP_CLIENT_ID).bind(home);
        q.execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
        Self {
            home,
            username,
            app_password: app.value.as_str().to_owned(),
            token: pat.value.as_str().to_owned(),
            invitation: invite,
            link,
            family,
        }
    }

    async fn check(&self, f: &Fixture, open: bool) {
        let passwords = AppPasswords::new(f.db().clone(), f.clock.clone());
        let result = passwords
            .authenticate(&self.username, &self.app_password)
            .await;
        assert_eq!(result.is_ok(), open);
        let verifier = f.token_verifier(Resource::Api);
        let result = verifier.verify(&self.token).await;
        assert_eq!(result.is_ok(), open);
        let preview = invites(f).preview(&self.invitation).await.unwrap();
        assert_eq!(preview.is_some(), open);
        let sql = "SELECT (SELECT revoked_at IS NOT NULL FROM core.share_links WHERE id = $1), (SELECT count(*) FROM core.invitations WHERE household_id = $2 AND revoked_at IS NULL), (SELECT count(*) FROM core.consent_grants WHERE household_id = $2), (SELECT count(*) FROM core.device_setups WHERE household_id = $2), (SELECT count(*) FROM core.app_passwords WHERE household_id = $2), (SELECT count(*) FROM core.personal_access_tokens WHERE household_id = $2), (SELECT bool_and(signed_out_at IS NOT NULL) FROM core.memberships WHERE household_id = $2)";
        let mut tx = f.db().instance_tx().await.unwrap();
        let q = sqlx::query_as::<_, (bool, i64, i64, i64, i64, i64, bool)>(sql);
        let rows = q
            .bind(self.link)
            .bind(self.home)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let (revoked, invites, consents, setups_left, apps, pats, signed_out) = rows;
        assert_eq!((revoked, signed_out), (!open, !open));
        let counts = [invites, consents, setups_left, apps, pats];
        assert!(counts.iter().all(|n| if open { *n > 0 } else { *n == 0 }));
        assert_eq!(sid_revoked(f, self.family).await, !open);
    }
}

#[tokio::test]
async fn deleting_a_household_revokes_what_opens_it() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let home = Home::new(&f).await;
    let ways = Ways::open(&f, home.id, home.member).await;
    let services = ServiceAccounts::new(f.db().clone());
    let service = services.create(home.id, Role::Member).await.unwrap();
    let service_ways = Ways::open(&f, home.id, service.id).await;
    assert!(secret_ok(&f, &service.client_id, &service.secret).await);
    let mut browser = Browser::new(&f);
    browser.sign_in(&f, home.member).await;
    let router = f.token_endpoint().await;
    let code = code_for(&browser, CLIENT.0, CLIENT.1, OFF, home.id, &[]).await;
    let tokens = exchange(&router, CLIENT.0, CLIENT.1, &code).await;
    assert_eq!(tokens.status, StatusCode::OK, "{:?}", tokens.body);
    delete_home(&f, &api, &home).await;
    ways.check(&f, false).await;
    service_ways.check(&f, false).await;
    assert!(!secret_ok(&f, &service.client_id, &service.secret).await);
    let verifier = f.token_verifier(Resource::Api);
    assert!(verifier.verify(&tokens.str("access_token")).await.is_err());
    let again = refresh(&router, CLIENT.0, &tokens.str("refresh_token")).await;
    assert_eq!(again.error(), Some("invalid_grant"));
}

#[tokio::test]
async fn another_households_links_and_passwords_stay() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let home = Home::new(&f).await;
    let other = f.household("Other").await;
    f.member(other, home.member, "member").await;
    let here = Ways::open(&f, home.id, home.member).await;
    let there = Ways::open(&f, other, home.member).await;
    let mut browser = Browser::new(&f);
    browser.sign_in(&f, home.member).await;
    f.clock.advance(time::Duration::seconds(2));
    delete_home(&f, &api, &home).await;
    here.check(&f, false).await;
    there.check(&f, true).await;
    let (_, tokens) = tokens(&f, &browser, other).await;
    let verifier = f.token_verifier(Resource::Api);
    let who = verifier.verify(&tokens.str("access_token")).await.unwrap();
    assert_eq!(who.household_id(), Some(other));
}

#[tokio::test]
async fn restored_household_opens_again_for_its_members() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let home = Home::new(&f).await;
    let store = HouseholdStore::new(f.db().clone());
    let mut browser = Browser::new(&f);
    browser.sign_in(&f, home.member).await;
    let request = params(CLIENT.0, CLIENT.1, SCOPE);
    f.clock.advance(time::Duration::seconds(2));
    delete_home(&f, &api, &home).await;
    f.clock.advance(time::Duration::seconds(2));
    wait_for_undo(&f).await;
    assert_eq!(store.restore(home.id, f.now()).await.unwrap(), "Home");
    let asked = browser.authorize(&request).await;
    assert!(asked.location.unwrap().starts_with("/login?"));
    f.clock.advance(time::Duration::seconds(2));
    browser.sign_in(&f, home.member).await;
    let (_, tokens) = tokens(&f, &browser, home.id).await;
    let verifier = f.token_verifier(Resource::Api);
    let who = verifier.verify(&tokens.str("access_token")).await.unwrap();
    assert_eq!(who.household_id(), Some(home.id));
    assert_eq!(who.membership_role(), Some(Role::Member));
}

#[tokio::test]
async fn restore_does_not_bring_links_or_app_passwords_back() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let home = Home::new(&f).await;
    let ways = Ways::open(&f, home.id, home.member).await;
    let services = ServiceAccounts::new(f.db().clone());
    let service = services.create(home.id, Role::Member).await.unwrap();
    let store = HouseholdStore::new(f.db().clone());
    delete_home(&f, &api, &home).await;
    wait_for_undo(&f).await;
    store.restore(home.id, f.now()).await.unwrap();
    ways.check(&f, false).await;
    assert!(!secret_ok(&f, &service.client_id, &service.secret).await);
    let rotated = services.rotate(home.id, service.id).await.unwrap();
    assert!(secret_ok(&f, &service.client_id, &rotated.secret).await);
    assert!(!secret_ok(&f, &service.client_id, &service.secret).await);
    let old = f.household("Old").await;
    let person = f.account("old").await;
    f.member(old, person, "owner").await;
    let old_ways = Ways::open(&f, old, person).await;
    let leftover = uuid::Uuid::now_v7();
    let mut tx = f.db().instance_tx().await.unwrap();
    let sql = "UPDATE core.households SET deleted_at = now() - interval '1 day' WHERE id = $1";
    let q = sqlx::query(sql).bind(old);
    q.execute(tx.conn()).await.unwrap();
    let q = sqlx::query(INSERT_LINK)
        .bind(leftover)
        .bind(old)
        .bind(person.uuid());
    q.execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    assert!(!link_revoked(&f, leftover).await);
    store.restore(old, f.now()).await.unwrap();
    old_ways.check(&f, false).await;
    assert!(link_revoked(&f, leftover).await);
}

#[tokio::test]
async fn a_sign_in_code_from_before_does_not_work_after_the_undo() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let home = Home::new(&f).await;
    let mut browser = Browser::new(&f);
    browser.sign_in(&f, home.member).await;
    let router = f.token_endpoint().await;
    let code = code_for(&browser, CLIENT.0, CLIENT.1, SCOPE, home.id, &[]).await;
    f.clock.advance(time::Duration::seconds(2));
    delete_home(&f, &api, &home).await;
    f.clock.advance(time::Duration::seconds(2));
    let store = HouseholdStore::new(f.db().clone());
    wait_for_undo(&f).await;
    store.restore(home.id, f.now()).await.unwrap();
    let refused = exchange(&router, CLIENT.0, CLIENT.1, &code).await;
    assert_eq!(refused.error(), Some("invalid_grant"));
}

#[tokio::test]
async fn an_undo_waits_and_ends_what_was_saved_meanwhile() {
    let f = Fixture::new().await;
    let api = f.api().await;
    let home = Home::new(&f).await;
    let store = HouseholdStore::new(f.db().clone());
    delete_home(&f, &api, &home).await;
    // As a request would that was accepted before the deletion.
    let late = uuid::Uuid::now_v7();
    let mut tx = f.db().instance_tx().await.unwrap();
    let insert = sqlx::query(INSERT_LINK).bind(late).bind(home.id);
    let insert = insert.bind(home.member.uuid()).execute(tx.conn());
    insert.await.unwrap();
    tx.commit().await.unwrap();

    let refused = store.restore(home.id, f.now()).await;
    assert!(
        matches!(refused, Err(AccountError::DeletedJustNow)),
        "{refused:?}"
    );
    assert!(!link_revoked(&f, late).await);
    assert_eq!(store.deleted().await.unwrap().len(), 1);

    wait_for_undo(&f).await;
    store.restore(home.id, f.now()).await.unwrap();
    assert!(link_revoked(&f, late).await);
}

#[tokio::test]
async fn restore_refuses_a_household_whose_purge_started() {
    let f = Fixture::new().await;
    let store = HouseholdStore::new(f.db().clone());
    let households = Households::new(f.db().clone());
    let home = f.household("Home").await;
    households.soft_delete(home).await.unwrap();
    wait_for_undo(&f).await;
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.households SET purge_started_at = now() WHERE id = $1")
        .bind(home)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let refused = store.restore(home, f.now()).await;
    assert!(
        matches!(refused, Err(AccountError::PurgeStarted)),
        "{refused:?}"
    );
    assert_eq!(store.deleted().await.unwrap(), Vec::new());
    let row = households.get(home).await.unwrap().unwrap();
    assert!(row.deleted_at.is_some());
}

#[tokio::test]
async fn restore_refuses_an_active_or_unknown_household() {
    let f = Fixture::new().await;
    let store = HouseholdStore::new(f.db().clone());
    let active = f.household("Active").await;
    let deleted = f.household("Deleted").await;
    let households = Households::new(f.db().clone());
    households.soft_delete(deleted).await.unwrap();
    wait_for_undo(&f).await;
    assert_eq!(store.restore(deleted, f.now()).await.unwrap(), "Deleted");
    for id in [active, deleted, HouseholdId::new()] {
        let refused = store.restore(id, f.now()).await;
        assert!(matches!(refused, Err(AccountError::NotFound)), "{id}");
    }
    assert_eq!(store.deleted().await.unwrap(), Vec::new());
    let mut tx = f.db().instance_tx().await.unwrap();
    let sql = "SELECT EXISTS (SELECT 1 FROM core.households WHERE deleted_at IS NOT NULL)";
    let gone: bool = sqlx::query_scalar(sql).fetch_one(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    assert!(!gone);
}

/// Ends the wait of the one statement that waits for a lock, as the statement timeout does.
async fn end_the_wait(f: &Fixture) {
    loop {
        let mut tx = f.db().instance_tx().await.unwrap();
        let ended: i64 = sqlx::query_scalar(
            "SELECT count(pg_cancel_backend(pid)) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        if ended > 0 {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

/// Someone is still saving, for example a large import, so the change of a member waits.
#[tokio::test]
async fn member_change_that_waits_too_long_says_try_again() {
    let f = Fixture::new().await;
    let home = Home::new(&f).await;
    let api = f.api().await;
    let owner = home.as_(&f, home.owner, Role::Owner);
    let member = format!("/household/members/{}", home.member);
    let mut saving = f.db().instance_tx().await.unwrap();
    sqlx::query("SELECT 1 FROM core.authz_revisions WHERE household_id = $1 FOR SHARE")
        .bind(home.id)
        .fetch_one(saving.conn())
        .await
        .unwrap();
    for (method, body) in [
        (Method::DELETE, None),
        (Method::PATCH, Some(json!({"role": "guest"}))),
    ] {
        let (answer, ()) = tokio::join!(
            api.send(&owner, method.clone(), &member, body, &[]),
            end_the_wait(&f)
        );
        assert_eq!(
            answer.status,
            StatusCode::SERVICE_UNAVAILABLE,
            "{method}: {}",
            answer.text
        );
        assert_eq!(answer.body["type"], "urn:stube:problem:not-ready");
    }
    assert_eq!(role_in(&f, home.id, home.member).await, "member");
    saving.commit().await.unwrap();

    let removed = api.send(&owner, Method::DELETE, &member, None, &[]).await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT, "{}", removed.text);
}
