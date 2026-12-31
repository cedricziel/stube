//! A member who is signed in to Hub, and what Hub signs in: their Watch, or the place in the
//! Files app and Finder.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

use http::{Method, StatusCode, header};
use serde_json::Value;
use stube_identity::oauth::clients::{
    APP_CLIENT_ID as APP, APP_PRIVATE_USE_REDIRECT, FILES_PROVIDER_CLIENT_ID as FILES,
    GRANT_TOKEN_EXCHANGE, WATCH_CLIENT_ID as WATCH,
};
use stube_identity::tokens::verify::Resource;
use stube_sdk::{HouseholdId, Principal};

use super::api::{Api, Response};
use super::device::{Tv, poll};
use super::oauth::{TokenAnswer, claims, code_for, exchange, refresh, token_request};

/// The route Hub asks at for the Watch.
pub const PATH: &str = "/me/watch-sign-ins";
/// The route Hub asks at for the Files app and Finder.
pub const FILES_PATH: &str = "/me/files-provider-sign-ins";
/// A sign-in of an app.
#[derive(Debug)]
pub struct SignedIn {
    /// The refresh family.
    pub sid: String,
    /// The access token.
    pub access: String,
    /// The refresh token.
    pub refresh: String,
}

/// A server with a member who is signed in to Hub.
#[derive(Debug)]
pub struct Home {
    /// The token endpoints, the household and its member.
    pub tv: Tv,
    /// The REST routes.
    pub api: Api,
    /// Hub.
    pub hub: SignedIn,
    /// The client Hub signs in, and the route it asks at.
    pub client: (&'static str, &'static str),
}

impl Home {
    /// A server with the modules the Watch shows.
    pub async fn new() -> Self {
        Self::with_modules(&["tasks", "calendar", "photos", "music"]).await
    }

    /// A server with files, where Hub signs the Files app and Finder in.
    pub async fn for_files() -> Self {
        let mut home = Self::with_modules(&["files", "photos"]).await;
        home.client = (FILES, FILES_PATH);
        home.grant_hub(&["core:read", "core:write", "files:read", "files:write"])
            .await;
        let answer = refresh(&home.tv.router, APP, &home.hub.refresh).await;
        home.hub = home.signed_in(&answer).await;
        home
    }

    /// A server with `modules`.
    pub async fn with_modules(modules: &[&str]) -> Self {
        let tv = Tv::with_modules(modules).await;
        let api = tv
            .fx
            .api_from(tv.fx.api_services().with_devices(tv.devices.clone()))
            .await;
        let browser = tv.browser().await;
        let code = code_for(
            &browser,
            APP,
            APP_PRIVATE_USE_REDIRECT,
            "openid offline_access core:read core:write",
            tv.household,
            &[],
        )
        .await;
        let answer = exchange(&tv.router, APP, APP_PRIVATE_USE_REDIRECT, &code).await;
        let mut home = Self {
            hub: SignedIn {
                sid: String::new(),
                access: String::new(),
                refresh: String::new(),
            },
            tv,
            api,
            client: (WATCH, PATH),
        };
        home.hub = home.signed_in(&answer).await;
        // The fixture's approval page knows neither module.
        home.grant_hub(&[
            "core:read",
            "core:write",
            "files:read",
            "tasks:read",
            "tasks:write",
            "calendar:read",
            "calendar:write",
        ])
        .await;
        let answer = refresh(&home.tv.router, APP, &home.hub.refresh).await;
        home.hub = home.signed_in(&answer).await;
        home
    }

    /// The sign-in in `answer`.
    pub async fn signed_in(&self, answer: &TokenAnswer) -> SignedIn {
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
        let access = answer.str("access_token");
        let sid = self.claims(&access).await["sid"].as_str().unwrap().into();
        SignedIn {
            sid,
            access,
            refresh: answer.str("refresh_token"),
        }
    }

    /// The claims of `access`.
    pub async fn claims(&self, access: &str) -> Value {
        claims(access, &self.tv.fx.jwks().await).0
    }

    /// Runs `sql`.
    pub async fn execute(&self, sql: &'static str) {
        let mut tx = self.tv.fx.db().instance_tx().await.unwrap();
        sqlx::query(sql).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// Makes `scopes` those of Hub's sign-in.
    pub async fn grant_hub(&self, scopes: &[&str]) {
        let mut tx = self.tv.fx.db().instance_tx().await.unwrap();
        sqlx::query("UPDATE core.refresh_families SET scopes = $2 WHERE id = $1::uuid")
            .bind(&self.hub.sid)
            .bind(scopes)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// How many codes are stored.
    pub async fn codes_stored(&self) -> i64 {
        let mut tx = self.tv.fx.db().instance_tx().await.unwrap();
        sqlx::query_scalar("SELECT count(*) FROM core.device_authorizations")
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    /// The caller behind `access`, as the gateway verifies it.
    pub async fn principal(&self, access: &str) -> Principal {
        let verifier = self.tv.fx.token_verifier(Resource::Api);
        verifier.verify(access).await.unwrap()
    }

    /// Whether `access` still works.
    pub async fn accepted(&self, access: &str) -> bool {
        let verifier = self.tv.fx.token_verifier(Resource::Api);
        verifier.verify(access).await.is_ok()
    }

    /// `POST` with the token `access`, held by `caller`.
    pub async fn ask_as(&self, caller: &Principal, access: &str) -> Response {
        let bearer = format!("Bearer {access}");
        let headers = [(header::AUTHORIZATION.as_str(), bearer.as_str())];
        self.api
            .send(caller, Method::POST, self.client.1, None, &headers)
            .await
    }

    /// [`Self::ask_as`] for whoever `access` stands for.
    pub async fn ask(&self, access: &str) -> Response {
        self.ask_as(&self.principal(access).await, access).await
    }

    /// A code for the client.
    pub async fn code(&self) -> String {
        self.code_of(&self.hub.access).await
    }

    /// A code asked for with Hub's token `access`.
    pub async fn code_of(&self, access: &str) -> String {
        let answer = self.ask(access).await;
        assert_eq!(answer.status, StatusCode::CREATED, "{}", answer.text);
        answer.body["code"].as_str().unwrap().to_owned()
    }

    /// Redeems `code` as the client.
    pub async fn redeem(&self, code: &str) -> TokenAnswer {
        poll(&self.tv.router, self.client.0, code).await
    }

    /// The client, signed in.
    pub async fn sign_in(&self) -> SignedIn {
        let answer = self.redeem(&self.code().await).await;
        self.signed_in(&answer).await
    }

    /// Moves Hub to `household`.
    pub async fn switch(&self, household: HouseholdId) {
        let household = household.to_string();
        let form = [
            ("grant_type", GRANT_TOKEN_EXCHANGE),
            ("client_id", APP),
            ("subject_token", self.hub.refresh.as_str()),
            (
                "subject_token_type",
                "urn:ietf:params:oauth:token-type:refresh_token",
            ),
            ("household", household.as_str()),
        ];
        let moved = token_request(&self.tv.router, &form, None).await;
        assert_eq!(moved.status, StatusCode::OK, "{:?}", moved.body);
    }

    /// `caller` ends the sign-in `sid`.
    pub async fn end(&self, caller: &Principal, sid: &str) -> Response {
        let path = format!("/me/sessions/{sid}");
        self.api
            .send(caller, Method::DELETE, &path, None, &[])
            .await
    }

    /// Fails while `held` can still get in.
    pub async fn assert_ended(&self, held: &SignedIn) {
        assert!(!self.accepted(&held.access).await);
        let answer = refresh(&self.tv.router, self.client.0, &held.refresh).await;
        assert_invalid_grant(&answer);
    }
}

/// Fails unless `answer` is `invalid_grant`.
#[track_caller]
pub fn assert_invalid_grant(answer: &TokenAnswer) {
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(answer.error(), Some("invalid_grant"), "{:?}", answer.body);
}
