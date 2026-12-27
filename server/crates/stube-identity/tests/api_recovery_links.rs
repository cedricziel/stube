//! `/api/v1/admin/accounts`: an instance admin lets a locked-out person back in.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use axum::body::Body;
use common::Fixture;
use common::api::{Api, Response, instance_admin};
use http::{Method, Request, StatusCode, header};
use serde_json::Value;
use stube_identity::accounts::Accounts;
use stube_identity::authn::session::NewSession;
use stube_sdk::principal::ClientId;
use stube_sdk::{AccountId, HouseholdId, Principal, Role};
use tower::ServiceExt as _;

const ACCOUNTS: &str = "/admin/accounts";

/// Ada runs the server; Olga owns a household that Mia belongs to.
struct Home {
    f: Fixture,
    api: Api,
    ada: Principal,
    household: HouseholdId,
    olga: AccountId,
    mia: AccountId,
}

impl Home {
    async fn new() -> Self {
        let f = Fixture::new().await;
        let api = f.api().await;
        let ada = instance_admin(&f, "ada", true).await;
        let household = f.household("Home").await;
        let olga = f.account("olga").await;
        f.member(household, olga, "owner").await;
        let mia = f.account("mia").await;
        f.member(household, mia, "member").await;
        Self {
            f,
            api,
            ada,
            household,
            olga,
            mia,
        }
    }

    fn role(&self, account: AccountId, role: Role) -> Principal {
        self.f.principal(
            account,
            Some((self.household, role)),
            &["openid", "core:read", "core:write", "core:admin"],
        )
    }

    async fn send(&self, who: &Principal, method: Method, account: &str) -> Response {
        let path = format!("{ACCOUNTS}/{account}/recovery-link");
        self.api.send(who, method, &path, None, &[]).await
    }

    /// The path of a new link for Mia.
    async fn link(&self) -> String {
        let made = self
            .send(&self.ada, Method::POST, &self.mia.to_string())
            .await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.text);
        let url = made.body["url"].as_str().unwrap();
        url.strip_prefix("https://home.example").unwrap().to_owned()
    }

    /// Opens (`GET`) or continues from (`POST`) a link, as a browser does.
    async fn open(&self, method: Method, path: &str) -> StatusCode {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::ORIGIN, "https://home.example")
            .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                [192, 0, 2, 10],
                40000,
            ))))
            .body(Body::empty())
            .unwrap();
        self.f.pages().oneshot(request).await.unwrap().status()
    }

    async fn assert_dead(&self, path: &str) {
        for method in [Method::GET, Method::POST] {
            assert_eq!(self.open(method, path).await, StatusCode::NOT_FOUND);
        }
    }

    async fn count(&self, sql: &'static str) -> i64 {
        let mut tx = self.f.db().instance_tx().await.unwrap();
        sqlx::query_scalar(sql)
            .bind(self.mia)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    async fn links(&self) -> i64 {
        self.count("SELECT count(*) FROM core.one_time_links WHERE account_id = $1")
            .await
    }

    /// What the account list says about Mia.
    async fn listed(&self) -> Value {
        let list = self.api.get(&self.ada, ACCOUNTS).await;
        assert_eq!(list.status, StatusCode::OK, "{}", list.text);
        let items = list.body["items"].as_array().unwrap();
        let mia = self.mia.to_string();
        items
            .iter()
            .find(|item| item["id"] == mia.as_str())
            .unwrap()
            .clone()
    }
}

#[tokio::test]
async fn an_admins_link_lets_the_person_back_in_once_and_ends_other_sign_ins() {
    let home = Home::new().await;
    home.f
        .sessions()
        .create(NewSession {
            account: home.mia,
            restricted: false,
            amr: Vec::new(),
            auth_time: home.f.now(),
            ip: None,
            user_agent: None,
        })
        .await
        .unwrap();

    let made = home
        .send(&home.ada, Method::POST, &home.mia.to_string())
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.text);
    assert_eq!(made.headers[header::CACHE_CONTROL], "no-store");
    let url = made.body["url"].as_str().unwrap();
    let path = url.strip_prefix("https://home.example").unwrap();

    assert_eq!(home.open(Method::GET, path).await, StatusCode::OK);
    assert_eq!(home.open(Method::POST, path).await, StatusCode::SEE_OTHER);
    let sessions = "SELECT count(*) FROM core.sessions WHERE account_id = $1";
    let restricted = "SELECT count(*) FROM core.sessions WHERE account_id = $1 AND restricted";
    assert_eq!(home.count(sessions).await, 1);
    assert_eq!(home.count(restricted).await, 1);
    home.assert_dead(path).await;
}

#[tokio::test]
async fn only_an_instance_admin_may_make_or_revoke_a_link() {
    let home = Home::new().await;
    let link = home.link().await;
    let ada = home.ada.account_id().unwrap();
    home.f.member(home.household, ada, "admin").await;

    for (who, refused) in [
        ("a member", home.role(home.mia, Role::Member)),
        ("a household owner", home.role(home.olga, Role::Owner)),
        (
            "an instance admin's household token",
            home.role(ada, Role::Admin),
        ),
        (
            "an account that lost the flag",
            instance_admin(&home.f, "fred", false).await,
        ),
        (
            "another app of the admin",
            home.ada.clone().with_client_id(ClientId::new("some-tool")),
        ),
    ] {
        for method in [Method::POST, Method::DELETE] {
            let answer = home
                .send(&refused, method.clone(), &home.mia.to_string())
                .await;
            assert_eq!(answer.status, StatusCode::FORBIDDEN, "{method} by {who}");
            assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
        }
    }
    let owner = home.role(home.olga, Role::Owner);
    let listed = home.api.get(&owner, ACCOUNTS).await;
    assert_eq!(listed.status, StatusCode::FORBIDDEN);

    // Nobody replaced or revoked it.
    assert_eq!(home.links().await, 1);
    assert_eq!(home.open(Method::GET, &link).await, StatusCode::OK);
}

#[tokio::test]
async fn a_link_needs_recent_authentication() {
    let home = Home::new().await;
    let link = home.link().await;
    home.f.clock.advance(time::Duration::minutes(11));

    for method in [Method::POST, Method::DELETE] {
        let refused = home.send(&home.ada, method, &home.mia.to_string()).await;
        assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
        assert_eq!(refused.problem(), "urn:stube:problem:step-up-required");
    }
    assert_eq!(home.links().await, 1);
    assert_eq!(home.open(Method::GET, &link).await, StatusCode::OK);
}

#[tokio::test]
async fn there_is_no_link_for_an_administrator_or_an_unknown_account() {
    let home = Home::new().await;
    let other = instance_admin(&home.f, "bea", true).await;
    let url = home
        .f
        .bootstrap()
        .issue_recovery_link("bea", home.f.now())
        .await
        .unwrap();
    let link = url.strip_prefix("https://home.example").unwrap();
    for admin in [&home.ada, &other] {
        let id = admin.account_id().unwrap().to_string();
        for method in [Method::POST, Method::DELETE] {
            let refused = home.send(&home.ada, method, &id).await;
            assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.text);
            assert_eq!(refused.problem(), "urn:stube:problem:conflict");
        }
    }
    // Nor does anyone cancel the link the server host made for Bea.
    assert_eq!(home.open(Method::GET, link).await, StatusCode::OK);

    Accounts::new(home.f.db().clone())
        .set_status(home.mia, stube_identity::accounts::AccountStatus::Disabled)
        .await
        .unwrap();
    for id in [
        home.mia.to_string(),
        AccountId::new().to_string(),
        "mia".into(),
    ] {
        for method in [Method::POST, Method::DELETE] {
            let refused = home.send(&home.ada, method, &id).await;
            assert_eq!(refused.status, StatusCode::NOT_FOUND, "{}", refused.text);
            assert_eq!(refused.problem(), "urn:stube:problem:not-found");
        }
    }
}

#[tokio::test]
async fn an_expired_replaced_or_revoked_link_does_nothing() {
    let home = Home::new().await;
    let first = home.link().await;
    let second = home.link().await;
    home.assert_dead(&first).await;

    let mia = home.mia.to_string();
    let revoked = home.send(&home.ada, Method::DELETE, &mia).await;
    assert_eq!(revoked.status, StatusCode::NO_CONTENT, "{}", revoked.text);
    home.assert_dead(&second).await;
    let again = home.send(&home.ada, Method::DELETE, &mia).await;
    assert_eq!(again.status, StatusCode::NOT_FOUND);

    let third = home.link().await;
    home.f.clock.advance_secs(3601);
    home.assert_dead(&third).await;
    // A fresh sign-in, because an hour passed.
    let ada = home.f.principal(
        home.ada.account_id().unwrap(),
        None,
        &["openid", "instance:admin"],
    );
    let expired = home.send(&ada, Method::DELETE, &mia).await;
    assert_eq!(expired.status, StatusCode::NOT_FOUND, "{}", expired.text);
}

#[tokio::test]
async fn a_link_dies_with_the_rights_behind_it() {
    let home = Home::new().await;
    let accounts = Accounts::new(home.f.db().clone());
    let link = home.link().await;

    accounts.set_instance_admin(home.mia, true).await.unwrap();
    home.assert_dead(&link).await;

    // Mia runs the server now; a link by Ada for Olga ends with Ada's flag.
    let olga = home.olga.to_string();
    let made = home.send(&home.ada, Method::POST, &olga).await;
    let url = made.body["url"].as_str().unwrap();
    let link = url.strip_prefix("https://home.example").unwrap();
    assert_eq!(home.open(Method::GET, link).await, StatusCode::OK);
    let ada = home.ada.account_id().unwrap();
    accounts.set_instance_admin(ada, false).await.unwrap();
    home.assert_dead(link).await;
}

#[tokio::test]
async fn an_admin_sees_waiting_links_and_owners_see_who_made_them() {
    let home = Home::new().await;
    assert!(home.listed().await["recovery_link_expires_at"].is_null());

    let link = home.link().await;
    let token = link.rsplit('/').next().unwrap();
    let mia = home.listed().await;
    assert!(mia["recovery_link_expires_at"].is_string(), "{mia}");
    assert_eq!(mia["display_name"], "mia");
    assert_eq!(mia["instance_admin"], false);

    let owner = home.role(home.olga, Role::Owner);
    let audit = home.api.get(&owner, "/household/audit/recoveries").await;
    let entry = &audit.body["items"][0];
    assert_eq!(entry["issued_by"]["display_name"], "ada");
    assert_eq!(entry["account"]["display_name"], "mia");
    assert!(entry["used_at"].is_null());
    let accounts = home.api.get(&home.ada, ACCOUNTS).await;
    for answer in [&audit, &accounts] {
        assert!(!answer.text.contains(token), "{}", answer.text);
    }

    home.open(Method::POST, &link).await;
    assert!(home.listed().await["recovery_link_expires_at"].is_null());
    let audit = home.api.get(&owner, "/household/audit/recoveries").await;
    assert!(audit.body["items"][0]["used_at"].is_string());

    home.link().await;
    home.f.clock.advance_secs(3601);
    assert!(home.listed().await["recovery_link_expires_at"].is_null());
}
