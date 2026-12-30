//! Driving `/oauth/authorize` like a browser: requests with a session
//! cookie, the authorization page's form, and the client's redirect.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

use std::sync::Arc;

use axum::body::Body;
use http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use stube_identity::authn::session::{Amr, NewSession};
use stube_identity::clock::Clock;
use stube_identity::egress::EgressError;
use stube_identity::oauth::cimd::{DocumentSource, FetchFuture};
use stube_sdk::AccountId;
use tower::ServiceExt;
use url::Url;

use super::Fixture;

/// A valid S256 challenge.
pub const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
/// The issuer of the test instance.
pub const ISSUER: &str = "https://home.example";
/// The dynamic client [`dynamic_client`] registers.
pub const TOOL: &str = "tool-client";
/// Its redirect.
pub const TOOL_REDIRECT: &str = "https://tool.example/cb";
/// A first-party client on the instance's own origin (the web desktop).
pub const WEB: &str = "stube-web";
/// Its redirect.
pub const WEB_REDIRECT: &str = "https://home.example/bff/callback";

/// Serves no client metadata document.
#[derive(Debug)]
pub struct NoDocuments;

impl DocumentSource for NoDocuments {
    fn fetch<'a>(&'a self, _url: &'a Url) -> FetchFuture<'a> {
        Box::pin(async { Err(EgressError::Status(404)) })
    }
}

/// A browser on the authorization endpoint.
#[derive(Debug)]
pub struct Browser {
    /// The pages.
    pub pages: axum::Router,
    /// The session cookie value, once signed in.
    pub cookie: Option<String>,
    /// What the browser asks for with `Accept-Language`.
    pub languages: Option<&'static str>,
    /// The last number of the browser's address.
    pub host: u8,
}

/// A response, read.
#[derive(Debug)]
pub struct Answer {
    /// The status.
    pub status: StatusCode,
    /// `Location`, if any.
    pub location: Option<String>,
    /// `Content-Security-Policy`.
    pub csp: String,
    /// `Set-Cookie`, if any.
    pub set_cookie: Option<String>,
    /// The body.
    pub body: String,
}

impl Answer {
    /// The query parameter `name` of the redirect.
    #[must_use]
    pub fn param(&self, name: &str) -> Option<String> {
        let location = self.location.as_deref()?;
        let url = Url::parse(location)
            .or_else(|_| Url::parse(ISSUER).unwrap().join(location))
            .ok()?;
        url.query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
    }

    /// The value of the hidden form field `name`.
    #[must_use]
    pub fn field(&self, name: &str) -> String {
        let marker = format!("name=\"{name}\" value=\"");
        let start = self.body.find(&marker).unwrap() + marker.len();
        let end = self.body[start..].find('"').unwrap();
        self.body[start..start + end].to_owned()
    }
}

impl Browser {
    /// A browser without a session.
    #[must_use]
    pub fn new(fx: &Fixture) -> Self {
        Self::at(fx, ISSUER)
    }

    /// A browser without a session on an instance at `public_url`.
    #[must_use]
    pub fn at(fx: &Fixture, public_url: &str) -> Self {
        Self::over(fx.authorize_pages(Arc::new(NoDocuments), public_url))
    }

    /// A browser without a session on `pages`.
    #[must_use]
    pub const fn over(pages: axum::Router) -> Self {
        Self {
            pages,
            cookie: None,
            languages: None,
            host: 10,
        }
    }

    /// Signs `account` in with a passkey at the clock's current time.
    pub async fn sign_in(&mut self, fx: &Fixture, account: AccountId) {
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
        self.cookie = Some(token.expose().to_owned());
    }

    /// Signs in through `/login/password` with password and TOTP, carrying
    /// `next` as the form does, and keeps the session cookie it sets.
    pub async fn sign_in_with_password(
        &mut self,
        next: &str,
        username: &str,
        password: &str,
        code: &str,
    ) -> Answer {
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("username", username)
            .append_pair("password", password)
            .append_pair("code", code)
            .append_pair("next", next)
            .finish();
        let answer = self
            .send(
                Request::builder()
                    .method(Method::POST)
                    .uri("/login/password")
                    .header(header::ORIGIN, ISSUER)
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded"),
                Body::from(form),
            )
            .await;
        if let Some(set_cookie) = answer.set_cookie.as_deref() {
            let pair = set_cookie.split(';').next().unwrap_or_default();
            if let Some(value) = pair.strip_prefix("__Host-stube_session=") {
                self.cookie = Some(value.to_owned());
            }
        }
        answer
    }

    async fn send(&self, request: http::request::Builder, body: Body) -> Answer {
        let mut request = request.extension(axum::extract::ConnectInfo(
            std::net::SocketAddr::from(([192, 0, 2, self.host], 40000)),
        ));
        if let Some(cookie) = &self.cookie {
            request = request.header(header::COOKIE, format!("__Host-stube_session={cookie}"));
        }
        if let Some(languages) = self.languages {
            request = request.header(header::ACCEPT_LANGUAGE, languages);
        }
        let response = self
            .pages
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let location = response
            .headers()
            .get(header::LOCATION)
            .map(|v| v.to_str().unwrap().to_owned());
        let csp = response
            .headers()
            .get(header::CONTENT_SECURITY_POLICY)
            .map(|v| v.to_str().unwrap().to_owned())
            .unwrap_or_default();
        let set_cookie = response
            .headers()
            .get(header::SET_COOKIE)
            .map(|v| v.to_str().unwrap().to_owned());
        let body = response.into_body().collect().await.unwrap().to_bytes();
        Answer {
            status,
            location,
            csp,
            set_cookie,
            body: String::from_utf8(body.to_vec()).unwrap(),
        }
    }

    /// `GET` a path.
    pub async fn get(&self, path: &str) -> Answer {
        self.send(
            Request::builder().method(Method::GET).uri(path),
            Body::empty(),
        )
        .await
    }

    /// `GET /oauth/authorize` with `params`.
    pub async fn authorize(&self, params: &[(&str, &str)]) -> Answer {
        let query = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(params)
            .finish();
        self.get(&format!("/oauth/authorize?{query}")).await
    }

    /// Answers the authorization page in `page` with `decision`
    /// (`allow`/`deny`) and, when given, `household`.
    pub async fn decide(&self, page: &Answer, decision: &str, household: Option<&str>) -> Answer {
        self.decide_with(page, decision, household, &[]).await
    }

    /// The same answer with the extra form fields `extra`, e.g. checked
    /// choices of the consent extensions.
    pub async fn decide_with(
        &self,
        page: &Answer,
        decision: &str,
        household: Option<&str>,
        extra: &[(&str, &str)],
    ) -> Answer {
        let mut form = url::form_urlencoded::Serializer::new(String::new());
        form.append_pair("csrf", &page.field("csrf"))
            .append_pair("request", &page.field("request"))
            .append_pair("decision", decision);
        if let Some(household) = household {
            form.append_pair("household", household);
        }
        form.extend_pairs(extra);
        self.submit("/oauth/authorize", ISSUER, form.finish()).await
    }

    /// `POST` of `form` to `path`.
    pub async fn post(&self, path: &str, form: &[(&str, &str)]) -> Answer {
        self.post_from(ISSUER, path, form).await
    }

    /// The same from a page of `origin`.
    pub async fn post_from(&self, origin: &str, path: &str, form: &[(&str, &str)]) -> Answer {
        let form = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(form)
            .finish();
        self.submit(path, origin, form).await
    }

    async fn submit(&self, path: &str, origin: &str, form: String) -> Answer {
        self.send(
            Request::builder()
                .method(Method::POST)
                .uri(path)
                .header(header::ORIGIN, origin)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded"),
            Body::from(form),
        )
        .await
    }
}

/// The parameters of a code request by `client` to `redirect` for `scope`.
#[must_use]
pub fn params<'a>(client: &'a str, redirect: &'a str, scope: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("response_type", "code"),
        ("client_id", client),
        ("redirect_uri", redirect),
        ("code_challenge", CHALLENGE),
        ("code_challenge_method", "S256"),
        ("scope", scope),
        ("state", "xyz"),
    ]
}

/// A member of one household, signed in, as the authorization endpoint sees it.
pub async fn member(fx: &Fixture, role: &str) -> (Browser, stube_sdk::HouseholdId, AccountId) {
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, role).await;
    let mut browser = Browser::new(fx);
    browser.sign_in(fx, account).await;
    (browser, household, account)
}

/// Registers the dynamic client [`TOOL`].
pub async fn dynamic_client(fx: &Fixture) {
    insert_client(fx, TOOL, "dynamic", TOOL_REDIRECT).await;
}

/// Seeds the first-party clients, among them the web client [`WEB`].
pub async fn web_client(fx: &Fixture) {
    app_client(fx).await;
}

/// A member of household "Home", signed in by the returned browser, with
/// the first-party clients seeded.
pub async fn web_member(fx: &Fixture) -> (Browser, stube_sdk::HouseholdId, AccountId) {
    web_client(fx).await;
    let household = fx.household("Home").await;
    let account = fx.account("alice").await;
    fx.member(household, account, "member").await;
    let mut browser = Browser::new(fx);
    browser.sign_in(fx, account).await;
    (browser, household, account)
}

/// Fails unless `result` is `invalid_grant`.
#[track_caller]
pub fn assert_invalid_grant<T: std::fmt::Debug>(
    result: &Result<T, stube_identity::web::WebTokenError>,
) {
    assert!(
        matches!(
            result,
            Err(stube_identity::web::WebTokenError::InvalidGrant(_))
        ),
        "{result:?}"
    );
}

/// Seeds the first-party clients `stube-app`, `stube-web` and `stube-cli`
/// for [`ISSUER`].
pub async fn app_client(fx: &Fixture) {
    stube_identity::oauth::clients::Clients::new(fx.db().clone(), fx.clock.clone())
        .seed_first_party(&ISSUER.parse().unwrap())
        .await
        .unwrap();
}

/// Registers the client `id` of `kind` with `redirect` as its only redirect URI.
pub async fn insert_client(fx: &Fixture, id: &str, kind: &str, redirect: &str) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.oauth_clients (id, kind, name, redirect_uris, grant_types, auth_method, created_at) \
         VALUES ($1, $2, 'Tool', ARRAY[$3], ARRAY['authorization_code', 'refresh_token'], 'none', now())",
    )
    .bind(id)
    .bind(kind)
    .bind(redirect)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// An issued code's row.
#[derive(Debug)]
pub struct CodeRow {
    /// Its household.
    pub household: Option<uuid::Uuid>,
    /// Its scopes.
    pub scopes: Vec<String>,
    /// Its `auth_time`.
    pub auth_time: time::OffsetDateTime,
}

/// The authorization codes issued so far, oldest first.
pub async fn codes(fx: &Fixture) -> Vec<CodeRow> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let rows: Vec<(Option<uuid::Uuid>, Vec<String>, time::OffsetDateTime)> = sqlx::query_as(
        "SELECT household_id, scopes, auth_time FROM core.authorization_codes ORDER BY expires_at",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows.into_iter()
        .map(|(household, scopes, auth_time)| CodeRow {
            household,
            scopes,
            auth_time,
        })
        .collect()
}

/// Makes `account` an instance admin.
pub async fn make_instance_admin(fx: &Fixture, account: AccountId) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.accounts SET instance_admin = true WHERE id = $1")
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// The PKCE verifier the token tests present.
pub const VERIFIER: &str = "dBjftJeZ4CVP-mJ92ZrkzKC8TRQZbm6jM0jrlZdaGT8";
/// Its S256 challenge, which [`code_for`] sends.
pub const VERIFIER_CHALLENGE: &str = "DzmZcb-I32eGqv06eqerygHF82lRjY3K_gBxYjLiEBs";

/// Runs the authorization flow for the account signed in by `browser` with
/// `extra` parameters, allowing it in `household` when asked, and returns
/// the code delivered to `redirect`.
pub async fn code_for(
    browser: &Browser,
    client: &str,
    redirect: &str,
    scope: &str,
    household: stube_sdk::HouseholdId,
    extra: &[(&str, &str)],
) -> String {
    let mut request: Vec<(&str, &str)> = params(client, redirect, scope)
        .into_iter()
        .map(|(k, v)| {
            (
                k,
                if k == "code_challenge" {
                    VERIFIER_CHALLENGE
                } else {
                    v
                },
            )
        })
        .collect();
    request.extend_from_slice(extra);
    let page = browser.authorize(&request).await;
    // A grant that already covers the request answers at once.
    if let Some(code) = page.param("code") {
        return code;
    }
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let household = household.to_string();
    let answer = browser.decide(&page, "allow", Some(&household)).await;
    answer.param("code").unwrap()
}

/// A token endpoint response, read.
#[derive(Debug)]
pub struct TokenAnswer {
    /// The status.
    pub status: StatusCode,
    /// The headers.
    pub headers: http::HeaderMap,
    /// The JSON body.
    pub body: serde_json::Value,
}

impl TokenAnswer {
    /// The OAuth `error`, if any.
    #[must_use]
    pub fn error(&self) -> Option<&str> {
        self.body["error"].as_str()
    }

    /// The string member `name`.
    #[must_use]
    pub fn str(&self, name: &str) -> String {
        self.body[name].as_str().unwrap().to_owned()
    }
}

/// `POST /oauth/token` with `form`, authenticated with HTTP Basic `basic`.
pub async fn token_request(
    router: &axum::Router,
    form: &[(&str, &str)],
    basic: Option<(&str, &str)>,
) -> TokenAnswer {
    oauth_post(router, "/oauth/token", form, basic).await
}

/// Posts `form` to the protocol endpoint `path`, with `basic` client
/// credentials if given.
pub async fn oauth_post(
    router: &axum::Router,
    path: &str,
    form: &[(&str, &str)],
    basic: Option<(&str, &str)>,
) -> TokenAnswer {
    use base64::Engine;
    let body = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(form)
        .finish();
    let mut request = Request::builder()
        .method(Method::POST)
        .uri(path)
        .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some((id, secret)) = basic {
        let encode =
            |v: &str| url::form_urlencoded::byte_serialize(v.as_bytes()).collect::<String>();
        let credentials = base64::engine::general_purpose::STANDARD.encode(format!(
            "{}:{}",
            encode(id),
            encode(secret)
        ));
        request = request.header(header::AUTHORIZATION, format!("Basic {credentials}"));
    }
    let response = router
        .clone()
        .oneshot(request.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    TokenAnswer {
        status,
        headers,
        body: serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    }
}

/// Exchanges `code` for tokens as the public client `client`.
pub async fn exchange(
    router: &axum::Router,
    client: &str,
    redirect: &str,
    code: &str,
) -> TokenAnswer {
    token_request(
        router,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("redirect_uri", redirect),
            ("code", code),
            ("code_verifier", VERIFIER),
        ],
        None,
    )
    .await
}

/// Refreshes `refresh_token` as the public client `client`.
pub async fn refresh(router: &axum::Router, client: &str, refresh_token: &str) -> TokenAnswer {
    token_request(
        router,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", client),
            ("refresh_token", refresh_token),
        ],
        None,
    )
    .await
}

/// The verified claims of the JWT `token` against `jwks`, and its header
/// `alg`.
#[must_use]
pub fn claims(token: &str, jwks: &[serde_json::Value]) -> (serde_json::Value, String) {
    let verified = stube_identity::tokens::jwt::verify_signature(token, jwks).unwrap();
    (verified.claims, verified.alg.as_str().to_owned())
}

/// Registers the confidential dynamic client `id` with `secret` (a
/// `stube_cs_` value) for [`TOOL_REDIRECT`].
pub async fn confidential_client(fx: &Fixture, id: &str, secret: &str) {
    let hash = stube_identity::crypto::OpaqueToken::parse(
        stube_identity::crypto::OpaqueKind::ClientSecret,
        secret,
    )
    .unwrap()
    .hash();
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.oauth_clients (id, kind, name, redirect_uris, grant_types, auth_method, \
           secret_hash, created_at) \
         VALUES ($1, 'dynamic', 'Server app', ARRAY[$2], ARRAY['authorization_code', 'refresh_token'], \
           'client_secret_basic', $3, now())",
    )
    .bind(id)
    .bind(TOOL_REDIRECT)
    .bind(hash.as_bytes().as_slice())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}
