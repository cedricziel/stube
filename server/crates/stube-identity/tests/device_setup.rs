//! Links that set up a device (one-tap-device-setup): created after a recent sign-in,
//! redeemed once for an app password, and dead once access ends.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use common::Fixture;
use common::api::{Api, Response};
use http::{HeaderMap, Method, Request, StatusCode, header};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use stube_identity::accounts::Accounts;
use stube_identity::authn::totp::TotpSecret;
use stube_identity::clock::Clock as _;
use stube_identity::device_setup::{
    Account, DeviceApp, DeviceSetupError, DeviceSetups, Protocol, Redeemed,
};
use stube_identity::pages::{Pages, PagesConfig};
use stube_identity::tokens::app_passwords::{
    AppPassword, AppPasswords, CreatedAppPassword, NewAppPassword,
};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::{AccountId, BoxFuture, HouseholdId, Principal, Problem, Role, SessionId};
use time::Duration;
use tower::ServiceExt as _;

const PATH: &str = "/me/device-setups";

/// The modules that are on, as the test switches them.
#[derive(Clone, Default)]
struct Switches {
    on: Arc<Mutex<BTreeSet<String>>>,
    /// What else happens while they are read next.
    meanwhile: Arc<Mutex<Option<BoxFuture<'static, ()>>>>,
}

impl Switches {
    fn set(&self, on: &[&str]) {
        *self.on.lock().unwrap() = on.iter().map(|&id| id.to_owned()).collect();
    }
}

impl HouseholdModules for Switches {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        module: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        Box::pin(async move { Ok(self.on.lock().unwrap().contains(module)) })
    }

    fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        Box::pin(async {
            let meanwhile = self.meanwhile.lock().unwrap().take();
            if let Some(meanwhile) = meanwhile {
                meanwhile.await;
            }
            Ok(self.on.lock().unwrap().clone())
        })
    }
}

struct Home {
    fx: Fixture,
    api: Api,
    setups: DeviceSetups,
    passwords: AppPasswords,
    modules: Switches,
    household: HouseholdId,
    olga: AccountId,
    alice: AccountId,
    /// The sign-in that makes the links.
    session: SessionId,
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
            DeviceApp::new("calendar", "Calendar", Protocol::CalDav).named("de", "Kalender"),
            DeviceApp::new("contacts", "Contacts", Protocol::CardDav).named("de", "Kontakte"),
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
            olga,
            alice,
            session: SessionId::new(),
        }
    }

    fn me(&self, role: Role) -> Principal {
        self.fx
            .principal(
                self.alice,
                Some((self.household, role)),
                &["openid", "core:read", "core:write"],
            )
            .with_session_id(self.session)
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
                "replaces": Vec::from_iter(replaces.map(|password| password.id)),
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

    /// A connection made by hand for one app and already in use.
    async fn by_hand(&self, app: &str) -> CreatedAppPassword {
        let scopes = [format!("{app}:read"), format!("{app}:write")];
        let made = self
            .passwords
            .create(
                self.alice,
                self.household,
                &NewAppPassword {
                    name: "iPhone",
                    scopes: &scopes.each_ref().map(String::as_str),
                },
            )
            .await
            .unwrap();
        assert!(self.works(&made).await);
        made
    }

    async fn works(&self, password: &CreatedAppPassword) -> bool {
        self.passwords
            .authenticate("alice", &password.value)
            .await
            .is_ok()
    }

    /// An answer of the setup page's routes to a browser with the origin `from`.
    async fn page(&self, method: Method, path: &str, from: &str, body: &str) -> Page {
        self.page_in("en", method, path, from, body).await
    }

    /// The same, for a browser that asks for `language`.
    async fn page_in(
        &self,
        language: &str,
        method: Method,
        path: &str,
        from: &str,
        body: &str,
    ) -> Page {
        let pages = Pages::new(
            PagesConfig::new("https://home.example".parse().unwrap()),
            self.fx
                .page_services()
                .with_device_setups(self.setups.clone()),
        )
        .router();
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header(header::ORIGIN, from)
            .header(header::ACCEPT_LANGUAGE, language)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                [192, 0, 2, 10],
                40000,
            ))))
            .body(Body::from(body.to_owned()))
            .unwrap();
        let answer = pages.oneshot(request).await.unwrap();
        let (status, headers) = (answer.status(), answer.headers().clone());
        let bytes = answer.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        Page {
            status,
            headers,
            text,
        }
    }

    /// Sends the page's form, or asks for the details.
    async fn submit(&self, path: &str, token: &str) -> Page {
        self.page(Method::POST, path, HOME, &format!("token={token}"))
            .await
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

    /// Another sign-in of `account` in an app.
    async fn sign_in(&self, account: AccountId) -> uuid::Uuid {
        let family = uuid::Uuid::now_v7();
        let mut tx = self.fx.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.refresh_families (id, client_id, account_id, resource, scopes, \
               auth_time, created_at, absolute_expires_at) \
             VALUES ($1, 'stube-app', $2, 'https://home.example/api', '{openid}', $3, $3, \
                     $3 + interval '90 days')",
        )
        .bind(family)
        .bind(account)
        .bind(self.fx.clock.now())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        family
    }

    /// Ends the sign-in `session` as a sign-out does.
    async fn sign_out(&self, session: uuid::Uuid) {
        let mut tx = self.fx.db().instance_tx().await.unwrap();
        for sql in [
            "UPDATE core.refresh_families SET revoked_at = now() WHERE id = $1",
            "INSERT INTO core.revoked_sids (sid, revoked_at, expires_at) \
             VALUES ($1, now(), now() + interval '1 day')",
        ] {
            sqlx::query(sql)
                .bind(session)
                .execute(tx.conn())
                .await
                .unwrap();
        }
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

const HOME: &str = "https://home.example";
const DETAILS: &str = "/device-setup/details";

struct Page {
    status: StatusCode,
    headers: HeaderMap,
    text: String,
}

fn token(made: &Response) -> String {
    made.body["url"]
        .as_str()
        .unwrap()
        .strip_prefix("https://home.example/device-setup#")
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn the_code_holds_the_link() {
    let home = Home::new().await;

    let made = home.post(both()).await;

    let svg = made.body["qr_svg"].as_str().unwrap();
    assert_eq!(common::qr::scan(svg), made.body["url"].as_str().unwrap());
    assert!(!svg.contains("alice"));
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
    let eve = home
        .fx
        .principal(
            account,
            Some((home.household, Role::Member)),
            &["openid", "core:write"],
        )
        .with_session_id(SessionId::new());
    let mine = home.set_up("iPhone", None).await;

    let mut body = both();
    body["replaces"] = json!([mine.password.password.id]);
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

#[tokio::test]
async fn replaces_every_connection_of_the_device() {
    let home = Home::new().await;
    let calendar = home.by_hand("calendar").await;
    let contacts = home.by_hand("contacts").await;
    let mut body = both();
    body["replaces"] = json!([calendar.password.id, contacts.password.id]);
    let made = home.post(body).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.text);
    let first = home.setups.redeem(&token(&made)).await.unwrap();

    // Naming one of them is enough: the setup that waits passes on what it replaces.
    let second = home.set_up("iPhone", Some(&calendar.password)).await;

    assert!(home.works(&calendar).await && home.works(&contacts).await);
    assert!(!home.sync(&first).await);
    assert!(home.sync(&second).await);
    assert_eq!(home.listed().await, [second.password.password.id]);
}

#[tokio::test]
async fn replaces_no_connection_that_opens_more() {
    let home = Home::new().await;
    let contacts = home.by_hand("contacts").await;
    let calendar = home.by_hand("calendar").await;

    let refused = home
        .post(json!({
            "name": "iPhone",
            "apps": ["contacts"],
            "replaces": [contacts.password.id, calendar.password.id],
        }))
        .await;

    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.text);
    assert_eq!(refused.body["errors"][0]["pointer"], "/replaces/1");
}

#[tokio::test]
async fn a_narrower_setup_keeps_a_wider_one_that_waits() {
    let home = Home::new().await;
    let calendar = home.by_hand("calendar").await;
    let wide = home.set_up("iPhone", Some(&calendar.password)).await;
    let made = home
        .post(json!({
            "name": "iPhone", "apps": ["calendar"], "replaces": [calendar.password.id],
        }))
        .await;

    let narrow = home.setups.redeem(&token(&made)).await.unwrap();

    assert!(home.sync(&narrow).await);
    assert!(!home.works(&calendar).await);
    assert!(home.sync(&wide).await);
}

#[tokio::test]
async fn the_sign_out_of_its_session_kills_the_link() {
    let home = Home::new().await;
    let token = home.link("iPhone", None).await;
    home.sign_out(home.session.uuid()).await;

    home.assert_dead(&token, "signed out").await;
}

/// Hub ends its fresh sign-in right after the request, so it names the one that stays.
#[tokio::test]
async fn the_link_ends_with_the_sign_in_it_names() {
    let home = Home::new().await;
    let olga = home.fx.account("olivia").await;
    let (stays, foreign) = (home.sign_in(home.alice).await, home.sign_in(olga).await);
    let mut body = both();
    for other in [foreign, uuid::Uuid::now_v7()] {
        body["session"] = json!(other);
        let refused = home.post(body.clone()).await;
        assert_eq!(refused.status, StatusCode::NOT_FOUND);
    }
    body["session"] = json!(stays);
    let made = home.post(body.clone()).await;
    let token = token(&made);

    home.sign_out(home.session.uuid()).await;
    assert!(home.setups.details(&token).await.is_ok());
    home.sign_out(stays).await;

    home.assert_dead(&token, "signed out").await;
    let ended = home.post(body).await;
    assert_eq!(ended.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_new_password_kills_the_link() {
    let home = Home::new().await;
    let token = home.link("iPhone", None).await;
    let secret = TotpSecret::generate().unwrap();
    let code = secret.code_at(home.fx.clock.now_unix());

    home.fx
        .passwords()
        .set(home.alice, "correct horse battery staple", &secret, &code)
        .await
        .unwrap();

    home.assert_dead(&token, "the password changed").await;
}

#[tokio::test]
async fn returning_to_the_household_revives_no_link() {
    let home = Home::new().await;
    let token = home.link("iPhone", None).await;

    Accounts::new(home.fx.db().clone())
        .remove_member(home.household, home.alice, home.alice)
        .await
        .unwrap();
    home.fx.member(home.household, home.alice, "member").await;

    home.assert_dead(&token, "left and came back").await;
}

#[tokio::test]
async fn a_link_made_before_the_membership_is_dead() {
    let home = Home::new().await;
    let accounts = Accounts::new(home.fx.db().clone());
    accounts
        .remove_member(home.household, home.alice, home.alice)
        .await
        .unwrap();
    // As when a request that was under way stores it after the removal.
    let late = home.link("iPhone", None).await;
    home.fx.member(home.household, home.alice, "member").await;

    home.assert_dead(&late, "made before the membership").await;

    let own = home.link("iPhone", None).await;
    accounts
        .change_role(home.household, home.olga, home.alice, Role::Admin)
        .await
        .unwrap();
    let redeemed = home.setups.redeem(&own).await.unwrap();
    assert!(home.works(&redeemed.password).await);
}

#[tokio::test]
async fn access_that_ends_midway_makes_no_password() {
    let home = Home::new().await;
    let token = home.link("iPhone", None).await;
    let (db, alice) = (home.fx.db().clone(), home.alice);
    *home.modules.meanwhile.lock().unwrap() = Some(Box::pin(async move {
        let mut tx = db.instance_tx().await.unwrap();
        sqlx::query("UPDATE core.memberships SET role = 'guest' WHERE account_id = $1")
            .bind(alice)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }));

    let redeemed = home.setups.redeem(&token).await;

    assert!(matches!(redeemed, Err(DeviceSetupError::Dead)));
    assert_eq!(home.listed().await, Vec::<uuid::Uuid>::new());
}

#[tokio::test]
async fn a_preview_does_not_use_the_link() {
    let home = Home::new().await;
    let token = home.link("iPhone", None).await;

    for _ in 0..30 {
        let page = home.page(Method::GET, "/device-setup", HOME, "").await;
        assert_eq!(page.status, StatusCode::OK);
        assert!(!page.text.contains("Home") && !page.text.contains("alice"));
    }

    let file = home.submit("/device-setup", &token).await;
    assert_eq!(file.status, StatusCode::OK);
    assert_eq!(
        file.headers[header::CONTENT_TYPE],
        "application/x-apple-aspen-config"
    );
    assert_eq!(
        file.headers[header::CONTENT_DISPOSITION],
        "attachment; filename=\"stube.mobileconfig\""
    );
    assert_eq!(file.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(home.listed().await.len(), 1);
}

#[tokio::test]
async fn the_details_need_a_living_token() {
    let home = Home::new().await;
    let token = home.link("iPhone", None).await;

    // More often than wrong tokens are allowed: a living one never counts.
    for _ in 0..25 {
        let details = home.submit(DETAILS, &token).await;
        assert_eq!(details.status, StatusCode::OK);
        assert_eq!(details.headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(
            serde_json::from_str::<Value>(&details.text).unwrap(),
            json!({
                "server": HOME, "household": "Home", "username": "alice",
                "device": "iPhone", "apps": ["Calendar", "Contacts"], "own": [],
            })
        );
    }
    home.setups.redeem(&token).await.unwrap();

    for (path, body) in [
        (DETAILS, format!("token={token}")),
        (DETAILS, "token=wrong".to_owned()),
        (DETAILS, String::new()),
    ] {
        let dead = home.page(Method::POST, path, HOME, &body).await;
        assert_eq!(dead.status, StatusCode::NOT_FOUND);
        assert_eq!(dead.text, "{\"message\":\"This link does not work.\"}");
    }
}

#[tokio::test]
async fn the_page_is_not_framed() {
    let home = Home::new().await;

    let page = home.page(Method::GET, "/device-setup", HOME, "").await;

    let policy = page.headers[header::CONTENT_SECURITY_POLICY]
        .to_str()
        .unwrap();
    for rule in ["frame-ancestors 'none'", "script-src 'self'"] {
        assert!(policy.contains(rule), "{policy}");
    }
    assert_eq!(page.headers[header::REFERRER_POLICY], "same-origin");
    assert_eq!(page.headers[header::CACHE_CONTROL], "no-store");
}

#[tokio::test]
async fn every_dead_link_looks_the_same() {
    let home = Home::new().await;
    let used = home.link("iPhone", None).await;
    home.setups.redeem(&used).await.unwrap();
    let mut pages = vec![
        home.submit("/device-setup", &used).await,
        home.submit("/device-setup", "wrong").await,
    ];
    let replaced = home.link("iPhone", None).await;
    let expired = home.link("iPhone", None).await;
    pages.push(home.submit("/device-setup", &replaced).await);
    home.fx.clock.advance(Duration::minutes(10));
    pages.push(home.submit("/device-setup", &expired).await);
    let left = home.link("iPhone", None).await;
    home.run("DELETE FROM core.memberships WHERE account_id = $1 AND household_id = $2")
        .await;
    pages.push(home.submit("/device-setup", &left).await);

    for page in &pages {
        assert_eq!(page.status, StatusCode::NOT_FOUND);
        assert_eq!(page.text, pages[0].text);
    }
    assert_eq!(home.listed().await.len(), 1);
}

#[tokio::test]
async fn another_site_cannot_redeem() {
    let home = Home::new().await;
    let token = home.link("iPhone", None).await;

    for from in ["https://evil.example", "null"] {
        for path in ["/device-setup", DETAILS] {
            let refused = home
                .page(Method::POST, path, from, &format!("token={token}"))
                .await;
            assert_eq!(refused.status, StatusCode::FORBIDDEN, "{path} from {from}");
        }
    }

    assert!(home.setups.redeem(&token).await.is_ok());
}

#[tokio::test]
async fn wrong_tokens_are_limited() {
    let home = Home::new().await;
    let token = home.link("iPhone", None).await;
    for path in ["/device-setup", DETAILS].iter().cycle().take(20) {
        assert_eq!(
            home.submit(path, "wrong").await.status,
            StatusCode::NOT_FOUND
        );
    }

    for path in ["/device-setup", DETAILS] {
        let limited = home.submit(path, "wrong").await;
        assert_eq!(limited.status, StatusCode::TOO_MANY_REQUESTS);
        assert!(limited.headers.contains_key(header::RETRY_AFTER));
    }
    // Behind a proxy that hides the addresses, everyone shares one.
    for path in [DETAILS, "/device-setup"] {
        assert_eq!(home.submit(path, &token).await.status, StatusCode::OK);
    }
}

#[tokio::test]
async fn a_failure_keeps_the_link() {
    let home = Home::new().await;
    let token = home.link("iPhone", None).await;
    let rename = async |sql: &'static str| {
        let mut tx = home.fx.db().instance_tx().await.unwrap();
        sqlx::query(sql).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    };
    rename("ALTER TABLE core.app_passwords RENAME COLUMN replaces TO broken").await;

    let failed = home.submit("/device-setup", &token).await;

    assert_eq!(failed.status, StatusCode::SERVICE_UNAVAILABLE);
    rename("ALTER TABLE core.app_passwords RENAME COLUMN broken TO replaces").await;
    assert_eq!(
        home.submit("/device-setup", &token).await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn device_setup_is_german_for_a_german_browser() {
    let home = Home::new().await;
    let get = async |method, path: &str, body: &str| {
        home.page_in("de-DE", method, path, HOME, body).await
    };
    let page = get(Method::GET, "/device-setup", "").await;
    for text in [
        "<html lang=\"de\">",
        "<h1>Dieses Gerät einrichten</h1>",
        "Einrichtungsdatei laden",
        "data-and=\"und\"",
    ] {
        assert!(page.text.contains(text), "{text}: {}", page.text);
    }

    let token = home.link("Phone", None).await;
    let details = get(
        Method::POST,
        "/device-setup/details",
        &format!("token={token}"),
    )
    .await;
    assert!(
        details.text.contains("\"Kalender\",\"Kontakte\""),
        "{}",
        details.text
    );
    let android = get(
        Method::POST,
        "/device-setup",
        &format!("token={token}&to=davx5"),
    )
    .await;
    for text in ["Weiter in DAVx5", "DAVx5 öffnen", "Kalender"] {
        assert!(android.text.contains(text), "{text}: {}", android.text);
    }

    let dead = get(Method::POST, "/device-setup", "token=no").await;
    assert!(
        dead.text.contains("Dieser Link funktioniert nicht"),
        "{}",
        dead.text
    );
    let dead = get(Method::POST, "/device-setup/details", "token=no").await;
    assert!(
        dead.text.contains("Dieser Link funktioniert nicht."),
        "{}",
        dead.text
    );
}
