//! `POST /api/v1/me/sign-out`: one request ends every sign-in of the caller's
//! account, and keeps the device it came from unless told otherwise.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use common::Fixture;
use common::api::{Api, Response};
use common::oauth::{
    Browser, TOOL, WEB, WEB_REDIRECT, assert_invalid_grant, claims, code_for, exchange, refresh,
    web_member,
};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use stube_identity::oauth::clients::{APP_CLIENT_ID, APP_PRIVATE_USE_REDIRECT};
use stube_identity::tokens::verify::Resource;
use stube_identity::web::WebTokenService;
use stube_sdk::principal::ClientId;
use stube_sdk::{AccountId, HouseholdId, Principal};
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
             VALUES (gen_random_uuid(), '\\x01', 'p', $1, $2, 'DAV', '{files:read}', now())",
            "INSERT INTO core.personal_access_tokens (id, token_hash, prefix, account_id, \
               household_id, name, resource, scopes, expires_at, created_at) \
             VALUES (gen_random_uuid(), '\\x02', 'p', $1, $2, 'Script', 'api', '{core:read}', \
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
        pages.push(
            home.web
                .exchange_handoff(parent, home.account, home.household, &scopes)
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
