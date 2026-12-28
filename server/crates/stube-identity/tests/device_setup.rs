//! Links that set up a device (one-tap-device-setup): created after a recent sign-in,
//! redeemed once for an app password, and dead once access ends.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use common::Fixture;
use common::api::{Api, Response};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use stube_identity::accounts::Accounts;
use stube_identity::device_setup::{
    Account, DeviceApp, DeviceSetupError, DeviceSetups, Protocol, Redeemed,
};
use stube_identity::tokens::app_passwords::{AppPassword, AppPasswords};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::{AccountId, BoxFuture, HouseholdId, Principal, Problem, Role};
use time::Duration;

const PATH: &str = "/me/device-setups";

/// The modules that are on, as the test switches them.
#[derive(Clone, Default)]
struct Switches(Arc<Mutex<BTreeSet<String>>>);

impl Switches {
    fn set(&self, on: &[&str]) {
        *self.0.lock().unwrap() = on.iter().map(|&id| id.to_owned()).collect();
    }
}

impl HouseholdModules for Switches {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        module: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        Box::pin(async move { Ok(self.0.lock().unwrap().contains(module)) })
    }

    fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        Box::pin(async { Ok(self.0.lock().unwrap().clone()) })
    }
}

struct Home {
    fx: Fixture,
    api: Api,
    setups: DeviceSetups,
    passwords: AppPasswords,
    modules: Switches,
    household: HouseholdId,
    alice: AccountId,
}

impl Home {
    async fn new() -> Self {
        Self::at("https://home.example").await
    }

    async fn at(public_url: &str) -> Self {
        let fx = Fixture::new().await;
        let household = fx.household("Home").await;
        let olga = fx.account("olga").await;
        fx.member(household, olga, "owner").await;
        let alice = fx.account("alice").await;
        fx.member(household, alice, "member").await;
        let modules = Switches::default();
        // Old is switched off, and Notes offers no account.
        modules.set(&["calendar", "contacts", "notes"]);
        let setups = DeviceSetups::new(
            fx.db().clone(),
            public_url.parse().unwrap(),
            fx.clock.clone(),
        )
        .with_apps(vec![
            DeviceApp::new("calendar", "Calendar", Protocol::CalDav),
            DeviceApp::new("contacts", "Contacts", Protocol::CardDav),
            DeviceApp::new("old", "Old", Protocol::CalDav),
        ])
        .with_modules(Arc::new(modules.clone()));
        Self {
            api: fx
                .api_from(fx.api_services().with_device_setups(setups.clone()))
                .await,
            passwords: AppPasswords::new(fx.db().clone(), fx.clock.clone()),
            setups,
            modules,
            fx,
            household,
            alice,
        }
    }

    fn me(&self, role: Role) -> Principal {
        self.fx.principal(
            self.alice,
            Some((self.household, role)),
            &["openid", "core:read", "core:write"],
        )
    }

    async fn post(&self, body: Value) -> Response {
        self.post_as(&self.me(Role::Member), body).await
    }

    async fn post_as(&self, who: &Principal, body: Value) -> Response {
        self.api
            .send(who, Method::POST, PATH, Some(body), &[])
            .await
    }

    /// The token of a new link for Alice's `name`.
    async fn link(&self, name: &str, replaces: Option<&AppPassword>) -> String {
        let made = self
            .post(json!({
                "name": name,
                "apps": ["calendar", "contacts"],
                "replaces": replaces.map(|password| password.id),
            }))
            .await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.text);
        token(&made)
    }

    async fn set_up(&self, name: &str, replaces: Option<&AppPassword>) -> Redeemed {
        let token = self.link(name, replaces).await;
        self.setups.redeem(&token).await.unwrap()
    }

    async fn sync(&self, setup: &Redeemed) -> bool {
        self.passwords
            .authenticate(&setup.account.username, &setup.password.value)
            .await
            .is_ok()
    }

    async fn listed(&self) -> Vec<uuid::Uuid> {
        let list = self.passwords.list(self.alice).await.unwrap();
        list.iter().map(|password| password.id).collect()
    }

    async fn run(&self, sql: &'static str) {
        let mut tx = self.fx.db().instance_tx().await.unwrap();
        sqlx::query(sql)
            .bind(self.alice)
            .bind(self.household)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn assert_dead(&self, token: &str, why: &str) {
        let before = self.listed().await;
        let redeemed = self.setups.redeem(token).await;
        assert!(
            matches!(
                redeemed,
                Err(DeviceSetupError::Dead | DeviceSetupError::Repeated)
            ),
            "{why}"
        );
        let details = self.setups.details(token).await;
        assert!(matches!(details, Err(DeviceSetupError::Dead)), "{why}");
        assert_eq!(self.listed().await, before, "{why}");
    }
}

fn token(made: &Response) -> String {
    made.body["url"]
        .as_str()
        .unwrap()
        .strip_prefix("https://home.example/device-setup#")
        .unwrap()
        .to_owned()
}

fn both() -> Value {
    json!({ "name": "iPhone", "apps": ["calendar", "contacts"] })
}

#[tokio::test]
async fn creates_no_password_before_redemption() {
    let home = Home::new().await;

    let made = home.post(both()).await;

    assert_eq!(made.status, StatusCode::CREATED, "{}", made.text);
    assert_eq!(made.headers["cache-control"], "no-store");
    assert_eq!(made.body["expires_at"], "2027-01-15T08:10:00Z");
    assert_eq!(home.listed().await, Vec::<uuid::Uuid>::new());

    let token = token(&made);
    let details = home.setups.details(&token).await.unwrap();
    assert_eq!(
        details,
        Account {
            username: "alice".into(),
            household: home.household,
            household_name: "Home".into(),
            device: "iPhone".into(),
            apps: details.apps.clone(),
            account: home.alice,
        }
    );
    assert_eq!(home.listed().await, Vec::<uuid::Uuid>::new());

    let setup = home.setups.redeem(&token).await.unwrap();
    assert_eq!(home.listed().await, [setup.password.password.id]);
    assert_eq!(setup.password.password.name, "iPhone");
    assert_eq!(
        setup.password.password.scopes,
        [
            "calendar:read",
            "calendar:write",
            "contacts:read",
            "contacts:write"
        ]
    );
    assert!(home.sync(&setup).await);
}

#[tokio::test]
async fn two_redemptions_make_one_password() {
    let home = Home::new().await;
    let token = home.link("iPhone", None).await;

    let (a, b) = tokio::join!(home.setups.redeem(&token), home.setups.redeem(&token));

    assert_eq!([a.is_ok(), b.is_ok()].iter().filter(|ok| **ok).count(), 1);
    assert_eq!(home.listed().await.len(), 1);
    home.assert_dead(&token, "used").await;
}

#[tokio::test]
async fn a_new_link_ends_the_last() {
    let home = Home::new().await;
    let first = home.link("iPhone", None).await;

    let second = home.link("iPad", None).await;

    home.assert_dead(&first, "replaced").await;
    assert!(home.setups.redeem(&second).await.is_ok());
}

#[tokio::test]
async fn a_retry_makes_a_new_link() {
    let route = stube_identity::api::routes(&stube_identity::api::ApiHandle::default())
        .into_iter()
        .find(|route| route.path == PATH && route.method == Method::POST)
        .unwrap();

    // The gateway keeps no copy of the answer, so a retry runs again.
    assert_eq!(route.meta.idempotency, stube_sdk::IdempotencyMode::None);
}

#[tokio::test]
async fn an_expired_link_is_dead() {
    let home = Home::new().await;
    let token = home.link("iPhone", None).await;
    home.fx.clock.advance(Duration::minutes(10));

    home.assert_dead(&token, "expired").await;
    assert_eq!(home.setups.sweep().await.unwrap(), 1);
    home.assert_dead("AbC", "malformed").await;
}

#[tokio::test]
async fn ended_access_kills_the_link() {
    for (why, sql) in [
        (
            "left",
            "DELETE FROM core.memberships WHERE account_id = $1 AND household_id = $2",
        ),
        (
            "guest",
            "UPDATE core.memberships SET role = 'guest' \
             WHERE account_id = $1 AND household_id = $2",
        ),
        (
            "disabled",
            "UPDATE core.accounts SET status = 'disabled' WHERE id = $1 AND $2 = $2",
        ),
    ] {
        let home = Home::new().await;
        let token = home.link("iPhone", None).await;
        home.run(sql).await;
        home.assert_dead(&token, why).await;
    }

    let home = Home::new().await;
    let token = home.link("iPhone", None).await;
    home.modules.set(&["calendar"]);
    home.assert_dead(&token, "an app was switched off").await;
}

#[tokio::test]
async fn a_repeated_request_is_noticed() {
    let home = Home::new().await;
    let token = home.link("iPhone", None).await;
    home.setups.redeem(&token).await.unwrap();

    let again = home.setups.redeem(&token).await;
    assert!(matches!(again, Err(DeviceSetupError::Repeated)));

    home.fx.clock.advance(Duration::minutes(2));
    let late = home.setups.redeem(&token).await;
    assert!(matches!(late, Err(DeviceSetupError::Dead)));
}

#[tokio::test]
async fn a_sign_out_kills_the_link() {
    let home = Home::new().await;
    let token = home.link("iPhone", None).await;
    let everywhere = home
        .api
        .send(
            &home.me(Role::Member),
            Method::POST,
            "/me/sign-out",
            Some(json!({})),
            &[],
        )
        .await;
    assert_eq!(everywhere.status, StatusCode::NO_CONTENT);
    home.assert_dead(&token, "signed out everywhere").await;

    let token = home.link("iPhone", None).await;
    let owner: AccountId = {
        let mut tx = home.fx.db().instance_tx().await.unwrap();
        sqlx::query_scalar("SELECT id FROM core.accounts WHERE username = 'olga'")
            .fetch_one(tx.conn())
            .await
            .unwrap()
    };
    Accounts::new(home.fx.db().clone())
        .sign_out_member(home.household, owner, home.alice, false, home.fx.now())
        .await
        .unwrap();
    home.assert_dead(&token, "signed out by the owner").await;
}

#[tokio::test]
async fn the_old_password_ends_on_first_use() {
    let home = Home::new().await;
    let old = home.set_up("iPhone", None).await;
    let other = home.set_up("iPad", None).await;
    assert!(home.sync(&old).await && home.sync(&other).await);

    let new = home.set_up("iPhone", Some(&old.password.password)).await;

    assert!(home.sync(&old).await, "it works until the new one is used");
    assert!(home.sync(&new).await);
    assert!(!home.sync(&old).await);
    assert!(home.sync(&new).await && home.sync(&other).await);
}

#[tokio::test]
async fn setups_never_used_leave_nothing_behind() {
    let home = Home::new().await;
    let used = home.set_up("iPhone", None).await;
    assert!(home.sync(&used).await);

    // The page can name the used password or the one that still waits.
    let second = home.set_up("iPhone", Some(&used.password.password)).await;
    let third = home.set_up("iPhone", Some(&second.password.password)).await;
    let fourth = home.set_up("iPhone", Some(&used.password.password)).await;

    assert_eq!(
        home.listed().await,
        [used.password.password.id, fourth.password.password.id]
    );
    assert!(!home.sync(&second).await && !home.sync(&third).await);
    assert!(home.sync(&fourth).await);
    assert_eq!(home.listed().await, [fourth.password.password.id]);
}

#[tokio::test]
async fn an_open_link_follows_the_first_use() {
    let home = Home::new().await;
    let used = home.set_up("iPhone", None).await;
    assert!(home.sync(&used).await);
    let waiting = home.set_up("iPhone", Some(&used.password.password)).await;
    let token = home.link("iPhone", Some(&used.password.password)).await;
    assert!(home.sync(&waiting).await);

    let last = home.setups.redeem(&token).await.unwrap();

    assert!(home.sync(&last).await);
    assert_eq!(home.listed().await, [last.password.password.id]);
}

#[tokio::test]
async fn replaces_only_its_own() {
    let home = Home::new().await;
    let account = home.fx.account("eve").await;
    home.fx.member(home.household, account, "member").await;
    let eve = home.fx.principal(
        account,
        Some((home.household, Role::Member)),
        &["openid", "core:write"],
    );
    let mine = home.set_up("iPhone", None).await;

    let mut body = both();
    body["replaces"] = json!(mine.password.password.id);
    let refused = home.post_as(&eve, body).await;

    assert_eq!(refused.status, StatusCode::NOT_FOUND);
    assert_eq!(refused.problem(), "urn:stube:problem:not-found");
    assert!(home.sync(&mine).await);
}

#[tokio::test]
async fn needs_a_recent_sign_in() {
    let home = Home::new().await;
    let old = home
        .fx
        .signed_in_ago(home.me(Role::Member), Duration::minutes(11));

    let refused = home.post_as(&old, both()).await;

    assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
    assert_eq!(refused.problem(), "urn:stube:problem:step-up-required");
}

#[tokio::test]
async fn refuses_a_guest() {
    let home = Home::new().await;

    let refused = home.post_as(&home.me(Role::Guest), both()).await;

    assert_eq!(refused.status, StatusCode::FORBIDDEN);
    assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
}

#[tokio::test]
async fn refuses_an_app_without_an_account() {
    let home = Home::new().await;

    for (apps, pointer) in [
        (json!([]), "/apps"),
        (json!(["calendar", "notes"]), "/apps/1"),
        (json!(["old"]), "/apps/0"),
    ] {
        let refused = home.post(json!({ "name": "iPhone", "apps": apps })).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{pointer}");
        assert_eq!(refused.body["errors"][0]["pointer"], pointer);
    }
}

#[tokio::test]
async fn refuses_an_address_a_phone_cannot_use() {
    for url in [
        "http://home.example",
        "https://localhost:8443",
        "https://127.0.0.1",
        "https://[::1]",
    ] {
        let home = Home::at(url).await;
        let refused = home.post(both()).await;
        assert_eq!(refused.status, StatusCode::CONFLICT, "{url}");
        assert_eq!(refused.problem(), "urn:stube:problem:conflict");
    }
}

#[tokio::test]
async fn too_many_links_are_refused() {
    let home = Home::new().await;
    for _ in 0..10 {
        home.link("iPhone", None).await;
    }

    let refused = home.post(both()).await;

    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(refused.headers.contains_key("retry-after"));
}
