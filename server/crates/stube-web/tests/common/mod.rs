//! A started identity with the BFF in front of it, and a browser with a
//! cookie jar. Each test binary declares it `pub mod common;`, so helpers one
//! binary leaves unused are not dead code.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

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
        let body = match form {
            Some(form) => {
                request = request
                    .header(header::ORIGIN, ORIGIN)
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
                Body::from(form)
            }
            None => Body::empty(),
        };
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

    /// Stores an instance-admin family beside the household family of the
    /// only web session, as the admin callback will, for the instance
    /// admin signed in by `browser`; returns its `sid`.
    pub async fn add_admin_family(&self, browser: &mut Browser) -> uuid::Uuid {
        use base64::Engine as _;
        use sha2::Digest as _;
        let verifier = "admin-verifier-0123456789-0123456789-0123456789";
        let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(sha2::Sha256::digest(verifier.as_bytes()));
        let authorize = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("response_type", "code")
            .append_pair("client_id", "stube-web")
            .append_pair("redirect_uri", &format!("{ORIGIN}/bff/callback"))
            .append_pair("scope", "openid instance:admin")
            .append_pair("state", "admin-state")
            .append_pair("nonce", "admin-nonce")
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("resource", &format!("{ORIGIN}/api"))
            .finish();
        let callback = self
            .authorize_until_callback(browser, &format!("/oauth/authorize?{authorize}"))
            .await;
        let location = url::Url::parse(callback.location().unwrap()).unwrap();
        let code = location
            .query_pairs()
            .find(|(k, _)| k == "code")
            .unwrap()
            .1
            .into_owned();
        let grant = self
            .bff
            .tokens
            .exchange_code(&code, verifier)
            .await
            .unwrap();
        assert_eq!(grant.household, None);
        let mut tx = self.db().instance_tx().await.unwrap();
        let id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM core.web_sessions")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        let sealed = self
            .bff
            .sealer
            .seal(
                "stube/web-session/admin/v1",
                id.as_bytes(),
                grant.refresh_token.unwrap().expose().as_bytes(),
            )
            .unwrap();
        sqlx::query(
            "UPDATE core.web_sessions SET admin_refresh_sealed = $2, admin_sid = $3, \
               admin_auth_time = $4 WHERE id = $1",
        )
        .bind(id)
        .bind(sealed)
        .bind(grant.sid)
        .bind(grant.auth_time)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        grant.sid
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
