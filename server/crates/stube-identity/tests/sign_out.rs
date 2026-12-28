//! `POST /api/v1/me/sign-out`: one request ends every sign-in of the caller's
//! account, and keeps the device it came from unless told otherwise.
//! `POST /api/v1/household/members/{id}/sign-out`: an administrator ends a
//! member's access to their household until the member signs in again.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::api::{Api, Response};
use common::oauth::{
    Browser, TOOL, TokenAnswer, WEB, WEB_REDIRECT, assert_invalid_grant, claims, code_for,
    exchange, params, refresh, token_request, web_member,
};
use common::{Fixture, wait_for_lock};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use stube_identity::oauth::clients::{APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT};
use stube_identity::tokens::jwt::{ACCESS_TYP, sign};
use stube_identity::tokens::keys::KeyAlg;
use stube_identity::tokens::verify::Resource;
use stube_identity::web::WebTokenService;
use stube_sdk::principal::ClientId;
use stube_sdk::{AccountId, HouseholdId, Principal, Role};
use uuid::Uuid;

const SCOPE: &str = "openid offline_access core:read core:write";
const SIGN_OUT: &str = "/me/sign-out";

/// A signed-in device: its grant's ID and tokens.
struct Device {
    sid: Uuid,
    access: String,
    refresh: String,
}

/// A member with a browser sign-in, and the services around them.
struct Home {
    fx: Fixture,
    api: Api,
    router: axum::Router,
    web: WebTokenService,
    browser: Browser,
    household: HouseholdId,
    account: AccountId,
}

impl Home {
    async fn new() -> Self {
        let fx = Fixture::new().await;
        let (browser, household, account) = web_member(&fx).await;
        Self {
            api: fx.api().await,
            router: fx.token_endpoint().await,
            web: fx.web_token_service().await,
            fx,
            browser,
            household,
            account,
        }
    }

    async fn phone(&self) -> Device {
        let (client, redirect) = (APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT);
        let code = code_for(&self.browser, client, redirect, SCOPE, self.household, &[]).await;
        let answer = exchange(&self.router, client, redirect, &code).await;
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
        let access = answer.str("access_token");
        let (claims, _) = claims(&access, &self.fx.jwks().await);
        Device {
            sid: claims["sid"].as_str().unwrap().parse().unwrap(),
            refresh: answer.str("refresh_token"),
            access,
        }
    }

    async fn web_code(&self) -> String {
        code_for(&self.browser, WEB, WEB_REDIRECT, SCOPE, self.household, &[]).await
    }

    async fn web_app(&self) -> Device {
        let code = self.web_code().await;
        let grant = self
            .web
            .exchange_code(&code, common::oauth::VERIFIER)
            .await
            .unwrap();
        Device {
            sid: grant.sid,
            access: grant.access_token.expose().to_owned(),
            refresh: grant.refresh_token.unwrap().expose().to_owned(),
        }
    }

    /// The principal the gateway builds for `device`'s requests.
    async fn principal(&self, device: &Device) -> Principal {
        self.fx
            .token_verifier(Resource::Api)
            .verify(&device.access)
            .await
            .unwrap()
    }

    async fn sign_out(&self, as_: &Principal, body: Value) -> Response {
        self.api
            .send(as_, Method::POST, SIGN_OUT, Some(body), &[])
            .await
    }

    async fn accepted(&self, device: &Device) -> bool {
        self.fx
            .token_verifier(Resource::Api)
            .verify(&device.access)
            .await
            .is_ok()
    }

    async fn count(&self, sql: &'static str) -> i64 {
        let mut tx = self.fx.db().instance_tx().await.unwrap();
        let count = sqlx::query_scalar(sql)
            .bind(self.account)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        count
    }

    /// Stores one app password and one personal access token.
    async fn app_credentials(&self) {
        let mut tx = self.fx.db().instance_tx().await.unwrap();
        for sql in [
            "INSERT INTO core.app_passwords (id, token_hash, prefix, account_id, household_id, \
               name, scopes, created_at) \
             VALUES (gen_random_uuid(), uuid_send(gen_random_uuid()), 'p', $1, $2, 'DAV', '{files:read}', now())",
            "INSERT INTO core.personal_access_tokens (id, token_hash, prefix, account_id, \
               household_id, name, resource, scopes, expires_at, created_at) \
             VALUES (gen_random_uuid(), uuid_send(gen_random_uuid()), 'p', $1, $2, 'Script', 'api', '{core:read}', \
               now() + interval '1 day', now())",
        ] {
            sqlx::query(sql)
                .bind(self.account)
                .bind(self.household)
                .execute(tx.conn())
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
    }

    async fn app_credentials_left(&self) -> i64 {
        self.count(
            "SELECT (SELECT count(*) FROM core.app_passwords WHERE account_id = $1) \
                  + (SELECT count(*) FROM core.personal_access_tokens WHERE account_id = $1)",
        )
        .await
    }

    async fn browser_sign_ins(&self) -> i64 {
        self.count("SELECT count(*) FROM core.sessions WHERE account_id = $1")
            .await
    }
}

#[tokio::test]
async fn the_phone_stops_and_this_browser_stays() {
    let home = Home::new().await;
    let phone = home.phone().await;
    let web = home.web_app().await;
    let me = home.principal(&web).await;

    let done = home.sign_out(&me, json!({})).await;
    assert_eq!(done.status, StatusCode::NO_CONTENT, "{}", done.text);

    assert!(!home.accepted(&phone).await);
    let refused = refresh(&home.router, APP_CLIENT_ID, &phone.refresh).await;
    assert_eq!(refused.error(), Some("invalid_grant"));
    assert_eq!(home.browser_sign_ins().await, 0);

    assert!(home.accepted(&web).await);
    home.web.refresh(&web.refresh).await.unwrap();
}

#[tokio::test]
async fn linked_grants_stay_with_this_device() {
    let home = Home::new().await;
    let scopes = ["core:read".to_owned(), "core:write".to_owned()];
    let (app, other) = (home.phone().await, home.phone().await);
    let mut pages = Vec::new();
    for parent in [app.sid, other.sid] {
        let now = stube_identity::clock::Clock::now(&*home.fx.clock);
        pages.push(
            home.web
                .exchange_handoff(parent, home.account, home.household, &scopes, now)
                .await
                .unwrap(),
        );
    }
    let verifier = home.fx.token_verifier(Resource::Api);
    // From a module page inside the app: the page and the app stay.
    let me = verifier
        .verify(pages[0].access_token.expose())
        .await
        .unwrap();
    let done = home.sign_out(&me, json!({ "keep_current": true })).await;
    assert_eq!(done.status, StatusCode::NO_CONTENT, "{}", done.text);

    assert!(home.accepted(&app).await);
    assert!(
        verifier
            .verify(pages[0].access_token.expose())
            .await
            .is_ok()
    );
    assert!(!home.accepted(&other).await);
    assert!(
        verifier
            .verify(pages[1].access_token.expose())
            .await
            .is_err()
    );
}

/// A refresh retry holds the app's grant and then ends the web sessions handed
/// over from it. A sign-out that took them the other way round would deadlock
/// with it, and PostgreSQL could cancel the sign-out.
#[tokio::test]
async fn a_sign_out_waits_for_a_refresh_retry() {
    for everywhere in [true, false] {
        let home = Home::new().await;
        let phone = home.phone().await;
        let scopes = ["core:read".to_owned()];
        let now = stube_identity::clock::Clock::now(&*home.fx.clock);
        let page = home
            .web
            .exchange_handoff(phone.sid, home.account, home.household, &scopes, now)
            .await
            .unwrap();
        let me = home
            .fx
            .principal(home.account, None, &["openid", "core:read", "core:write"]);
        let owner = home.owner().await;

        let mut retry = home.fx.db().instance_tx().await.unwrap();
        // Stored behind the page's row, the app's is not found first by chance:
        // changing an indexed column moves it.
        for parent in [Some(phone.sid), None] {
            sqlx::query("UPDATE core.refresh_families SET parent_sid = $2 WHERE id = $1")
                .bind(phone.sid)
                .bind(parent)
                .execute(retry.conn())
                .await
                .unwrap();
        }
        retry.commit().await.unwrap();

        let mut retry = home.fx.db().instance_tx().await.unwrap();
        sqlx::query("UPDATE core.refresh_families SET retried_at = retried_at WHERE id = $1")
            .bind(phone.sid)
            .execute(retry.conn())
            .await
            .unwrap();
        let sign_out = async {
            if everywhere {
                home.sign_out(&me, json!({ "keep_current": false })).await
            } else {
                home.sign_member_out(&owner, home.account, json!({})).await
            }
        };
        let (done, ()) = tokio::join!(sign_out, async {
            wait_for_lock(&mut retry).await;
            sqlx::query("UPDATE core.refresh_families SET retried_at = NULL WHERE parent_sid = $1")
                .bind(phone.sid)
                .execute(retry.conn())
                .await
                .unwrap();
            retry.commit().await.unwrap();
        });
        assert_eq!(done.status, StatusCode::NO_CONTENT, "{}", done.text);
        assert!(!home.accepted(&phone).await);
        assert!(!home.token_accepted(page.access_token.expose()).await);
    }
}

#[tokio::test]
async fn this_device_can_end_too() {
    let home = Home::new().await;
    let web = home.web_app().await;
    let me = home.principal(&web).await;
    let done = home.sign_out(&me, json!({ "keep_current": false })).await;
    assert_eq!(done.status, StatusCode::NO_CONTENT, "{}", done.text);
    assert!(!home.accepted(&web).await);
    assert_invalid_grant(&home.web.refresh(&web.refresh).await);
}

#[tokio::test]
async fn code_from_before_is_refused() {
    let home = Home::new().await;
    let web = home.web_app().await;
    let code = home.web_code().await;
    let me = home.principal(&web).await;
    home.sign_out(&me, json!({})).await;
    let refused = home.web.exchange_code(&code, common::oauth::VERIFIER).await;
    assert_invalid_grant(&refused);
}

#[tokio::test]
async fn app_passwords_and_tokens_end_only_when_chosen() {
    let home = Home::new().await;
    home.app_credentials().await;
    let me = home.principal(&home.web_app().await).await;
    home.sign_out(&me, json!({})).await;
    assert_eq!(home.app_credentials_left().await, 2);
    let done = home
        .sign_out(&me, json!({ "revoke_app_credentials": true }))
        .await;
    assert_eq!(done.status, StatusCode::NO_CONTENT, "{}", done.text);
    assert_eq!(home.app_credentials_left().await, 0);
}

#[tokio::test]
async fn other_accounts_stay_signed_in() {
    let home = Home::new().await;
    let phone = home.phone().await;
    let bob = home.fx.account("bob").await;
    let me = home
        .fx
        .principal(bob, None, &["openid", "core:read", "core:write"]);
    let done = home
        .sign_out(
            &me,
            json!({ "keep_current": false, "revoke_app_credentials": true }),
        )
        .await;
    assert_eq!(done.status, StatusCode::NO_CONTENT, "{}", done.text);
    assert!(home.accepted(&phone).await);
    assert_eq!(home.browser_sign_ins().await, 1);
}

#[tokio::test]
async fn only_a_stube_app_signs_out_everywhere() {
    let home = Home::new().await;
    home.app_credentials().await;
    let phone = home.phone().await;
    common::oauth::dynamic_client(&home.fx).await;
    let me = home.principal(&phone).await;
    // Another OAuth client, and a personal access token as the gateway names it.
    for client in [TOOL.to_owned(), format!("pat:{}", Uuid::now_v7())] {
        let other = me.clone().with_client_id(ClientId::new(client.clone()));
        let refused = home
            .sign_out(&other, json!({ "revoke_app_credentials": true }))
            .await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{client}");
        assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
    }
    assert!(home.accepted(&phone).await);
    assert_eq!(home.browser_sign_ins().await, 1);
    assert_eq!(home.app_credentials_left().await, 2);
}

#[tokio::test]
async fn retry_leaves_a_new_sign_in_alone() {
    let mut home = Home::new().await;
    let me = home.principal(&home.web_app().await).await;
    let key = [("Idempotency-Key", "\"sign-out-1\"")];
    let send = async |home: &Home| {
        home.api
            .send(&me, Method::POST, SIGN_OUT, Some(json!({})), &key)
            .await
    };
    assert_eq!(send(&home).await.status, StatusCode::NO_CONTENT);
    home.browser.sign_in(&home.fx, home.account).await;
    let phone = home.phone().await;
    assert_eq!(send(&home).await.status, StatusCode::NO_CONTENT);
    assert!(home.accepted(&phone).await);
}

impl Home {
    /// An owner of alice's household.
    async fn owner(&self) -> Principal {
        let id = self.fx.account("olga").await;
        self.fx.member(self.household, id, "owner").await;
        self.staff(id, Role::Owner)
    }

    fn staff(&self, id: AccountId, role: Role) -> Principal {
        self.fx.principal(
            id,
            Some((self.household, role)),
            &["openid", "core:read", "core:write", "core:admin"],
        )
    }

    async fn sign_member_out(&self, by: &Principal, target: AccountId, body: Value) -> Response {
        let path = format!("/household/members/{target}/sign-out");
        self.api
            .send(by, Method::POST, &path, Some(body), &[])
            .await
    }

    /// Alice is signed out of the household by an owner.
    async fn signed_out_of_household(&self) {
        let owner = self.owner().await;
        let done = self.sign_member_out(&owner, self.account, json!({})).await;
        assert_eq!(done.status, StatusCode::NO_CONTENT, "{}", done.text);
    }

    /// A second household alice is a member of.
    async fn elsewhere(&self) -> HouseholdId {
        let other = self.fx.household("Elsewhere").await;
        self.fx.member(other, self.account, "member").await;
        other
    }

    /// `device`'s refresh token exchanged for one in `household`.
    async fn switch(&self, refresh: &str, household: HouseholdId) -> TokenAnswer {
        token_request(
            &self.router,
            &[
                (
                    "grant_type",
                    "urn:ietf:params:oauth:grant-type:token-exchange",
                ),
                ("subject_token", refresh),
                (
                    "subject_token_type",
                    "urn:ietf:params:oauth:token-type:refresh_token",
                ),
                ("household", &household.to_string()),
                ("client_id", APP_CLIENT_ID),
            ],
            None,
        )
        .await
    }

    async fn token_accepted(&self, token: &str) -> bool {
        self.fx
            .token_verifier(Resource::Api)
            .verify(token)
            .await
            .is_ok()
    }
}

#[tokio::test]
async fn admin_signs_a_member_out() {
    let home = Home::new().await;
    home.app_credentials().await;
    let phone = home.phone().await;
    home.signed_out_of_household().await;

    assert!(!home.accepted(&phone).await);
    let refused = refresh(&home.router, APP_CLIENT_ID, &phone.refresh).await;
    assert_eq!(refused.error(), Some("invalid_grant"));
    assert_eq!(home.app_credentials_left().await, 2);
    let role = home
        .count("SELECT count(*) FROM core.memberships WHERE account_id = $1 AND role = 'member'")
        .await;
    assert_eq!(role, 1);
}

#[tokio::test]
async fn who_may_sign_whom_out() {
    let home = Home::new().await;
    let phone = home.phone().await;
    let mut staff = std::collections::HashMap::new();
    for (name, role, stored) in [
        ("olga", Role::Owner, "owner"),
        ("adam", Role::Admin, "admin"),
        ("anna", Role::Admin, "admin"),
        ("mia", Role::Member, "member"),
        ("gus", Role::Guest, "guest"),
    ] {
        let id = home.fx.account(name).await;
        home.fx.member(home.household, id, stored).await;
        staff.insert(name, (id, home.staff(id, role)));
    }
    for (by, target) in [
        ("mia", "gus"),
        ("gus", "mia"),
        ("adam", "olga"),
        ("adam", "anna"),
    ] {
        let refused = home
            .sign_member_out(&staff[by].1, staff[target].0, json!({}))
            .await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{by} {target}");
        assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
    }
    assert!(home.accepted(&phone).await);
    let stranger = home.fx.account("sam").await;
    let unknown = home
        .sign_member_out(&staff["olga"].1, stranger, json!({}))
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    for (by, target) in [("adam", "mia"), ("olga", "adam")] {
        let done = home
            .sign_member_out(&staff[by].1, staff[target].0, json!({}))
            .await;
        assert_eq!(done.status, StatusCode::NO_CONTENT, "{by} {target}");
    }
}

#[tokio::test]
async fn old_sign_in_is_step_up_required() {
    let home = Home::new().await;
    let phone = home.phone().await;
    let owner = home.owner().await;
    let stale = owner
        .clone()
        .with_auth_time(home.fx.now() - time::Duration::minutes(11));
    let refused = home.sign_member_out(&stale, home.account, json!({})).await;
    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    assert_eq!(refused.problem(), "urn:stube:problem:step-up-required");
    let tool = owner.with_client_id(ClientId::new(TOOL));
    let refused = home.sign_member_out(&tool, home.account, json!({})).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert!(home.accepted(&phone).await);
}

#[tokio::test]
async fn own_account_and_service_accounts_are_a_conflict() {
    let home = Home::new().await;
    let owner = home.owner().await;
    let service = home.fx.account("robot").await;
    home.fx.member(home.household, service, "member").await;
    let mut tx = home.fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET kind = 'service' WHERE id = $1")
        .bind(service)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // The list says which one it is, so a client need not offer it.
    let list = home
        .api
        .send(&owner, Method::GET, "/household/members", None, &[])
        .await;
    let list: Value = serde_json::from_str(&list.text).unwrap();
    let kinds: Vec<_> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| (m["username"].as_str().unwrap(), m["kind"].as_str()))
        .collect();
    let (person, service_kind) = (Some("person"), Some("service"));
    assert_eq!(
        kinds,
        [("alice", person), ("olga", person), ("robot", service_kind)]
    );
    for target in [owner.account_id().unwrap(), service] {
        let refused = home.sign_member_out(&owner, target, json!({})).await;
        assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.text);
        assert_eq!(refused.problem(), "urn:stube:problem:conflict");
    }
}

#[tokio::test]
async fn code_from_before_the_household_sign_out_is_refused() {
    let home = Home::new().await;
    let code = home.web_code().await;
    home.signed_out_of_household().await;
    let refused = home.web.exchange_code(&code, common::oauth::VERIFIER).await;
    assert_invalid_grant(&refused);
}

#[tokio::test]
async fn missing_sign_in_time_is_too_old() {
    let home = Home::new().await;
    let phone = home.phone().await;
    let other = home.elsewhere().await;
    let moved = home.switch(&phone.refresh, other).await;
    assert_eq!(moved.status, StatusCode::OK, "{:?}", moved.body);
    // Tokens for both households under one live `sid`, without `auth_time`.
    let key = home.fx.signing_keys().active(KeyAlg::EdDSA).await.unwrap();
    let (mut claims, _) = claims(&phone.access, &home.fx.jwks().await);
    claims.as_object_mut().unwrap().remove("auth_time").unwrap();
    let mut bare = |household: HouseholdId| {
        claims["hh"] = json!(household.to_string());
        sign(&key, ACCESS_TYP, &claims).unwrap()
    };
    let (here, there) = (bare(home.household), bare(other));
    assert!(home.token_accepted(&here).await);
    home.signed_out_of_household().await;
    assert!(!home.token_accepted(&here).await);
    assert!(home.token_accepted(&there).await);
}

#[tokio::test]
async fn refused_switch_spends_nothing() {
    let home = Home::new().await;
    let phone = home.phone().await;
    let other = home.elsewhere().await;
    let moved = home.switch(&phone.refresh, other).await;
    assert_eq!(moved.status, StatusCode::OK, "{:?}", moved.body);
    home.signed_out_of_household().await;

    // The token it had for the household ends although its grant lives on.
    assert!(!home.accepted(&phone).await);
    let token = moved.str("refresh_token");
    let refused = home.switch(&token, home.household).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert_eq!(refused.error(), Some("login_required"));
    assert!(home.token_accepted(&moved.str("access_token")).await);
    let kept = refresh(&home.router, APP_CLIENT_ID, &token).await;
    assert_eq!(kept.status, StatusCode::OK, "{:?}", kept.body);
}

#[tokio::test]
async fn the_other_household_is_untouched() {
    let mut home = Home::new().await;
    let here = home.household;
    home.household = home.elsewhere().await;
    home.app_credentials().await;
    let phone = home.phone().await;
    home.household = here;
    home.app_credentials().await;
    let owner = home.owner().await;
    let done = home
        .sign_member_out(
            &owner,
            home.account,
            json!({ "revoke_app_credentials": true }),
        )
        .await;
    assert_eq!(done.status, StatusCode::NO_CONTENT, "{}", done.text);
    assert!(home.accepted(&phone).await);
    // Only those of the other household.
    assert_eq!(home.app_credentials_left().await, 2);
    assert_eq!(home.browser_sign_ins().await, 1);
}

#[tokio::test]
async fn signed_in_browser_must_sign_in_again() {
    let home = Home::new().await;
    let request = params(APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, SCOPE);
    home.signed_out_of_household().await;
    let asked = home.browser.authorize(&request).await;
    let location = asked.location.unwrap();
    assert!(location.starts_with("/login?"), "{location}");

    // Another household can still be picked, this one cannot.
    home.elsewhere().await;
    let page = home.browser.authorize(&request).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let household = home.household.to_string();
    let answer = home.browser.decide(&page, "allow", Some(&household)).await;
    let location = answer.location.unwrap();
    assert!(location.starts_with("/login?"), "{location}");
}

#[tokio::test]
async fn silent_request_is_login_required() {
    let home = Home::new().await;
    home.signed_out_of_household().await;
    let request = params(APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT, SCOPE);
    let silent = [request.as_slice(), &[("prompt", "none")]].concat();
    let refused = home.browser.authorize(&silent).await;
    assert_eq!(refused.param("error").as_deref(), Some("login_required"));
}

#[tokio::test]
async fn new_sign_in_works() {
    let mut home = Home::new().await;
    home.signed_out_of_household().await;
    home.fx.clock.advance(time::Duration::seconds(2));
    home.browser.sign_in(&home.fx, home.account).await;
    let phone = home.phone().await;
    assert!(home.accepted(&phone).await);
    let kept = refresh(&home.router, APP_CLIENT_ID, &phone.refresh).await;
    assert_eq!(kept.status, StatusCode::OK, "{:?}", kept.body);
}
