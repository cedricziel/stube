//! A started identity with the BFF in front of it, and a browser with a
//! cookie jar. Each test binary declares it `pub mod common;`, so helpers one
//! binary leaves unused are not dead code.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

pub mod api;

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::body::Body;
use http::{HeaderMap, Method, Request, StatusCode, header};
use http_body_util::BodyExt as _;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::sealer::{KeyRing, PgSealer};
use stube_db::testing::TestDb;
use stube_identity::authn::session::{Amr, NewSession, Sessions};
use stube_identity::clock::{Clock as _, ManualClock};
use stube_identity::tokens::verify::Resource;
use stube_identity::{Identity, IdentityConfig, ServerSettings};
use stube_sdk::sealer::Sealer;
use stube_sdk::{AccountId, HouseholdId};
use stube_web::BffServices;
use tower::ServiceExt as _;

/// The instance's public URL.
pub const ORIGIN: &str = "https://home.example";

/// Identity and the BFF on a fresh database.
#[expect(missing_debug_implementations, reason = "a test fixture")]
pub struct Harness {
    /// The database.
    pub test_db: TestDb,
    /// The clock identity and the BFF read.
    pub clock: Arc<ManualClock>,
    /// Identity's pages and the BFF.
    pub router: axum::Router,
    /// The BFF's services, which the router serves.
    pub bff: BffServices,
    /// Identity, started.
    pub identity: Identity,
    _dir: tempfile::TempDir,
}

/// A response, read.
#[derive(Debug)]
pub struct Answer {
    /// The status.
    pub status: StatusCode,
    /// The headers.
    pub headers: HeaderMap,
    /// The body.
    pub body: String,
}

impl Answer {
    /// `Location`.
    #[must_use]
    pub fn location(&self) -> Option<&str> {
        self.headers
            .get(header::LOCATION)
            .map(|v| v.to_str().unwrap())
    }

    /// Every `Set-Cookie`.
    #[must_use]
    pub fn set_cookies(&self) -> Vec<&str> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap())
            .collect()
    }

    /// The hidden form field `name`.
    #[must_use]
    pub fn field(&self, name: &str) -> String {
        let marker = format!("name=\"{name}\" value=\"");
        let start = self.body.find(&marker).unwrap() + marker.len();
        let end = self.body[start..].find('"').unwrap();
        self.body[start..start + end].to_owned()
    }

    /// The body as JSON.
    #[must_use]
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap()
    }
}

/// A browser: a cookie jar.
#[derive(Debug, Default, Clone)]
pub struct Browser {
    /// Cookies by name.
    pub jar: BTreeMap<String, String>,
}

impl Harness {
    /// A migrated database with identity started and the BFF in front.
    pub async fn new() -> Self {
        let test_db = TestDb::new().await.unwrap();
        let db = test_db.db().clone();
        migrate(
            &db,
            &[
                stube_db::core_migrations(),
                stube_identity::migrations(),
                stube_web::migrations(),
            ],
        )
        .await
        .unwrap();
        let (keys, _) = KeyRing::generate(1).unwrap();
        let sealer: Arc<dyn Sealer> = Arc::new(PgSealer::new(keys));
        let clock = Arc::new(ManualClock::new(
            time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap(),
        ));
        let dir = tempfile::TempDir::new().unwrap();
        let identity = Identity::start(
            db.clone(),
            sealer.clone(),
            &IdentityConfig::default(),
            ServerSettings::new(ORIGIN.parse().unwrap(), dir.path().to_owned()),
            clock.clone(),
        )
        .await
        .unwrap();
        let bff = BffServices::new(
            db,
            sealer,
            identity.web_token_service(),
            ORIGIN.parse().unwrap(),
            Vec::new(),
            clock.clone(),
            identity.token_verifier(Resource::Api),
        );
        let router = identity
            .protocol_router()
            .merge(stube_web::bff_router(bff.clone()));
        Self {
            test_db,
            clock,
            router,
            bff,
            identity,
            _dir: dir,
        }
    }

    /// The BFF's services with `verifier` in place of identity's.
    #[must_use]
    pub fn bff_with(&self, verifier: Arc<dyn stube_sdk::TokenVerifier>) -> BffServices {
        BffServices::new(
            self.bff.db.clone(),
            self.bff.sealer.clone(),
            self.bff.tokens.clone(),
            self.bff.public_url.clone(),
            self.bff.modules.clone(),
            self.bff.clock.clone(),
            verifier,
        )
    }

    /// The database.
    #[must_use]
    pub fn db(&self) -> &stube_db::Db {
        self.test_db.db()
    }

    /// Creates a household.
    pub async fn household(&self, name: &str) -> HouseholdId {
        Households::new(self.db().clone())
            .create(name)
            .await
            .unwrap()
            .id
    }

    /// Inserts a person account; its display name is the capitalised username.
    pub async fn account(&self, username: &str) -> AccountId {
        let id = AccountId::new();
        let mut tx = self.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
             VALUES ($1, 'person', $2, initcap($2), now())",
        )
        .bind(id)
        .bind(username)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// Inserts a membership.
    pub async fn member(&self, household: HouseholdId, account: AccountId, role: &str) {
        let mut tx = self.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, $3, now())",
        )
        .bind(household)
        .bind(account)
        .bind(role)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// A browser signed in to identity's pages with a passkey.
    pub async fn signed_in(&self, account: AccountId) -> Browser {
        let (token, _) = Sessions::new(self.db().clone(), self.clock.clone())
            .create(NewSession {
                account,
                restricted: false,
                amr: vec![Amr::Hwk],
                auth_time: self.clock.now(),
                ip: None,
                user_agent: None,
            })
            .await
            .unwrap();
        let mut browser = Browser::default();
        browser
            .jar
            .insert("__Host-stube_session".into(), token.expose().to_owned());
        browser
    }

    /// Sends a request from `browser`, keeping the cookies it sets.
    pub async fn send(
        &self,
        browser: &mut Browser,
        method: Method,
        uri: &str,
        form: Option<String>,
    ) -> Answer {
        self.send_with(browser, method, uri, form, &[]).await
    }

    /// `GET uri` from `browser` with `headers`.
    pub async fn get_with(
        &self,
        browser: &mut Browser,
        uri: &str,
        headers: &[(&str, &str)],
    ) -> Answer {
        self.send_with(browser, Method::GET, uri, None, headers)
            .await
    }

    /// `POST uri` from `browser` with `headers` and no body.
    pub async fn post(&self, browser: &mut Browser, uri: &str, headers: &[(&str, &str)]) -> Answer {
        self.send_with(browser, Method::POST, uri, None, headers)
            .await
    }

    /// Sends a request with `headers` from `browser`, keeping the cookies it
    /// sets.
    async fn send_with(
        &self,
        browser: &mut Browser,
        method: Method,
        uri: &str,
        form: Option<String>,
        headers: &[(&str, &str)],
    ) -> Answer {
        match form {
            Some(form) => {
                let mut all: Vec<(&str, &str)> = vec![
                    (header::ORIGIN.as_str(), ORIGIN),
                    ("content-type", "application/x-www-form-urlencoded"),
                ];
                all.extend_from_slice(headers);
                self.send_raw(browser, method, uri, Body::from(form), &all)
                    .await
            }
            None => {
                self.send_raw(browser, method, uri, Body::empty(), headers)
                    .await
            }
        }
    }

    /// `POST uri` with a JSON `body` and `headers` from `browser`.
    pub async fn post_json(
        &self,
        browser: &mut Browser,
        uri: &str,
        json: &str,
        headers: &[(&str, &str)],
    ) -> Answer {
        let mut all: Vec<(&str, &str)> = vec![
            (header::ORIGIN.as_str(), ORIGIN),
            ("content-type", "application/json"),
        ];
        all.extend_from_slice(headers);
        self.send_raw(
            browser,
            Method::POST,
            uri,
            Body::from(json.to_owned()),
            &all,
        )
        .await
    }

    /// Sends a request with `headers` and `body` from `browser`, keeping the
    /// cookies it sets.
    async fn send_raw(
        &self,
        browser: &mut Browser,
        method: Method,
        uri: &str,
        body: Body,
        headers: &[(&str, &str)],
    ) -> Answer {
        let uri = uri.strip_prefix(ORIGIN).unwrap_or(uri);
        let mut request =
            Request::builder()
                .method(method)
                .uri(uri)
                .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                    [192, 0, 2, 10],
                    40000,
                ))));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        if !browser.jar.is_empty() {
            let cookies: Vec<String> = browser
                .jar
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            request = request.header(header::COOKIE, cookies.join("; "));
        }
        let response = self
            .router
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        let answer = Answer {
            status: parts.status,
            headers: parts.headers,
            body: String::from_utf8(body.collect().await.unwrap().to_bytes().to_vec()).unwrap(),
        };
        for cookie in answer.set_cookies() {
            let (pair, _) = cookie.split_once(';').unwrap_or((cookie, ""));
            let (name, value) = pair.split_once('=').unwrap();
            if cookie.contains("Max-Age=0") {
                browser.jar.remove(name);
            } else {
                browser.jar.insert(name.to_owned(), value.to_owned());
            }
        }
        answer
    }

    /// `GET uri` from `browser`.
    pub async fn get(&self, browser: &mut Browser, uri: &str) -> Answer {
        self.send(browser, Method::GET, uri, None).await
    }

    /// Runs `/bff/login?{query}` up to identity's redirect to the callback,
    /// allowing on the "Continue as" page; returns that redirect.
    pub async fn sign_in_until_callback(&self, browser: &mut Browser, query: &str) -> Answer {
        let login = self.get(browser, &format!("/bff/login?{query}")).await;
        assert_eq!(login.status, StatusCode::SEE_OTHER, "{}", login.body);
        self.authorize_until_callback(browser, login.location().unwrap())
            .await
    }

    /// Runs the authorization request `authorize` (a URI) up to identity's
    /// redirect to the callback, allowing on the "Continue as" page; returns
    /// that redirect.
    pub async fn authorize_until_callback(&self, browser: &mut Browser, authorize: &str) -> Answer {
        let page = self.get(browser, authorize).await;
        if page.status == StatusCode::SEE_OTHER {
            return page;
        }
        assert_eq!(page.status, StatusCode::OK, "{}", page.body);
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("csrf", &page.field("csrf"))
            .append_pair("request", &page.field("request"))
            .append_pair("decision", "allow")
            .finish();
        let answer = self
            .send(browser, Method::POST, "/oauth/authorize", Some(form))
            .await;
        assert_eq!(answer.status, StatusCode::SEE_OTHER, "{}", answer.body);
        assert!(
            answer
                .location()
                .unwrap()
                .starts_with(&format!("{ORIGIN}/bff/callback?")),
            "{answer:?}"
        );
        answer
    }

    /// A member of "Home" signed in to the web desktop.
    pub async fn web_member(&self) -> (Browser, HouseholdId, AccountId) {
        let household = self.household("Home").await;
        let account = self.account("alice").await;
        self.member(household, account, "member").await;
        let mut browser = self.signed_in(account).await;
        let callback = self.sign_in_until_callback(&mut browser, "").await;
        let done = self.get(&mut browser, callback.location().unwrap()).await;
        assert_eq!(done.status, StatusCode::SEE_OTHER, "{}", done.body);
        (browser, household, account)
    }

    /// Makes `account` an instance admin.
    pub async fn make_instance_admin(&self, account: AccountId) {
        let mut tx = self.db().instance_tx().await.unwrap();
        sqlx::query("UPDATE core.accounts SET instance_admin = true WHERE id = $1")
            .bind(account)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// Signs the instance admin signed in by `browser` in as administrator
    /// (`purpose=admin`), which stores an instance-admin family beside the
    /// household family of the only web session; returns its `sid`.
    pub async fn add_admin_family(&self, browser: &mut Browser) -> uuid::Uuid {
        let done = self.purpose_sign_in(browser, "admin").await;
        assert!(done.body.contains("data-ok=\"true\""), "{}", done.body);
        let mut tx = self.db().instance_tx().await.unwrap();
        let sid: uuid::Uuid = sqlx::query_scalar("SELECT admin_sid FROM core.web_sessions")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        sid
    }

    /// Runs `/bff/login?purpose={purpose}&mode=popup` from `browser` to the
    /// end; returns the callback's page.
    pub async fn purpose_sign_in(&self, browser: &mut Browser, purpose: &str) -> Answer {
        let login = self
            .get(browser, &format!("/bff/login?purpose={purpose}&mode=popup"))
            .await;
        assert_eq!(login.status, StatusCode::SEE_OTHER, "{}", login.body);
        let callback = self
            .authorize_until_callback(browser, login.location().unwrap())
            .await;
        let location = callback.location().unwrap().to_owned();
        self.get(browser, &location).await
    }

    /// How many web sessions are stored.
    pub async fn web_sessions(&self) -> i64 {
        let mut tx = self.db().instance_tx().await.unwrap();
        let count = sqlx::query_scalar("SELECT count(*) FROM core.web_sessions")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        count
    }
}
