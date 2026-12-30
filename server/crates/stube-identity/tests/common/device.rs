//! A TV that signs in with a code, and the person who answers.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::ConnectInfo;
use http::{Method, StatusCode};
use serde_json::json;
use stube_identity::authn::ip::ClientIpConfig;
use stube_identity::authn::session::{Amr, NewSession, Session};
use stube_identity::clock::Clock;
use stube_identity::oauth::clients::{
    GRANT_DEVICE_CODE, GRANT_REFRESH_TOKEN, GRANT_TOKEN_EXCHANGE, TV_CLIENT_ID,
};
use stube_identity::oauth::token::device::{
    Approval, Decided, DeviceGrants, DeviceRequest, UserCode,
};
use stube_identity::pages::{Pages, PagesConfig};
use stube_sdk::{AccountId, HouseholdId, Role};

use super::Fixture;
use super::oauth::{
    Browser, ISSUER, NoDocuments, TokenAnswer, app_client, oauth_post, token_request,
};

/// The device endpoints with a member of household "Home" who can answer.
pub struct Tv {
    /// The database and its services.
    pub fx: Fixture,
    /// The service behind the endpoint and the page.
    pub devices: DeviceGrants,
    /// `/oauth/device_authorization` and `/oauth/token`.
    pub router: axum::Router,
    /// The household.
    pub household: HouseholdId,
    /// The person.
    pub account: AccountId,
    /// The person's sign-in.
    pub session: Session,
}

impl std::fmt::Debug for Tv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tv").finish_non_exhaustive()
    }
}

/// The two codes of a request.
#[derive(Debug)]
pub struct Codes {
    /// What the device polls with.
    pub device: String,
    /// What the person reads.
    pub user: String,
}

impl Codes {
    /// The codes in `answer`.
    #[must_use]
    pub fn of(answer: &TokenAnswer) -> Self {
        assert_eq!(answer.status, StatusCode::OK, "{:?}", answer.body);
        Self {
            device: answer.str("device_code"),
            user: answer.str("user_code"),
        }
    }
}

/// The address requests come from.
#[must_use]
pub fn peer() -> ConnectInfo<SocketAddr> {
    ConnectInfo(SocketAddr::from(([192, 0, 2, 20], 40000)))
}

/// Asks for a code as `client`.
pub async fn start(router: &axum::Router, client: &str, scope: &str) -> TokenAnswer {
    let form = [("client_id", client), ("scope", scope)];
    oauth_post(router, "/oauth/device_authorization", &form, None).await
}

/// Polls with `device_code` as `client`.
pub async fn poll(router: &axum::Router, client: &str, device_code: &str) -> TokenAnswer {
    let form = [
        ("grant_type", GRANT_DEVICE_CODE),
        ("client_id", client),
        ("device_code", device_code),
    ];
    token_request(router, &form, None).await
}

impl Tv {
    /// A server with Photos and Music.
    pub async fn new() -> Self {
        Self::with_modules(&["photos", "music"]).await
    }

    /// A server with `modules`.
    pub async fn with_modules(modules: &[&str]) -> Self {
        let fx = Fixture::new().await;
        app_client(&fx).await;
        let household = fx.household("Home").await;
        let account = fx.account("alice").await;
        fx.member(household, account, "member").await;
        let (token, _) = fx
            .sessions()
            .create(NewSession {
                account,
                restricted: false,
                amr: vec![Amr::Hwk],
                auth_time: fx.clock.now(),
                ip: None,
                user_agent: None,
            })
            .await
            .unwrap();
        let session = fx.sessions().lookup(token.expose()).await.unwrap().unwrap();
        let endpoint = fx.token_service().await;
        let devices = DeviceGrants::new(
            endpoint.clone(),
            modules.iter().map(|&module| module.to_owned()).collect(),
            fx.sealer.clone(),
        );
        let router = endpoint
            .router()
            .merge(devices.clone().router(ClientIpConfig::default()))
            .layer(axum::Extension(peer()));
        Self {
            fx,
            devices,
            router,
            household,
            account,
            session,
        }
    }

    /// Stores the client `id` of `kind` with the device, refresh and exchange grants.
    pub async fn device_client(&self, id: &str, kind: &str) {
        let mut tx = self.fx.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.oauth_clients (id, kind, name, redirect_uris, grant_types, \
               auth_method, created_at) VALUES ($1, $2, 'Stube TV', '{}', $3, 'none', now())",
        )
        .bind(id)
        .bind(kind)
        .bind([GRANT_DEVICE_CODE, GRANT_REFRESH_TOKEN, GRANT_TOKEN_EXCHANGE])
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// The person's browser, signed in.
    pub async fn browser(&self) -> Browser {
        let services = self
            .fx
            .authorize_services(Arc::new(NoDocuments), ISSUER)
            .with_devices(self.devices.clone());
        let config = PagesConfig::new(ISSUER.parse().unwrap());
        let mut browser = Browser::over(Pages::new(config, services).router());
        browser.sign_in(&self.fx, self.account).await;
        browser
    }

    /// Asks for a code as the TV app.
    pub async fn start(&self) -> Codes {
        Codes::of(&start(&self.router, TV_CLIENT_ID, "photos:read music:read").await)
    }

    /// The waiting request behind `codes`.
    pub async fn find(&self, codes: &Codes) -> Option<DeviceRequest> {
        let code = UserCode::parse(&codes.user).unwrap();
        self.devices.find(&code).await.unwrap()
    }

    /// The person's approval for `household`.
    #[must_use]
    pub fn approval(&self, household: HouseholdId) -> Approval {
        Approval::new(
            self.account,
            household,
            self.session.id,
            self.session.auth_time,
        )
    }

    /// The person allows `request` in their household.
    pub async fn answer(&self, request: &DeviceRequest) -> Decided {
        let approval = self.approval(self.household);
        self.devices.approve(&request.id, &approval).await.unwrap()
    }

    /// The person allows the request behind `codes`.
    pub async fn approve(&self, codes: &Codes) {
        let request = self.find(codes).await.unwrap();
        assert_eq!(self.answer(&request).await, Decided::Approved);
    }

    /// The person signs out on all devices, this one too.
    pub async fn sign_out_everywhere(&self) {
        let api = self.fx.api().await;
        let household = Some((self.household, Role::Member));
        let person = self.fx.principal(self.account, household, &["core:write"]);
        let body = json!({ "keep_current": false });
        let answer = api
            .send(&person, Method::POST, "/me/sign-out", Some(body), &[])
            .await;
        assert_eq!(answer.status, StatusCode::NO_CONTENT, "{}", answer.text);
    }
}
