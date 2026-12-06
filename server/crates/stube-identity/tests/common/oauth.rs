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
pub const WEB_REDIRECT: &str = "https://home.example/auth/callback";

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
        Self {
            pages: fx.authorize_pages(Arc::new(NoDocuments), public_url),
            cookie: None,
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

    async fn send(&self, request: http::request::Builder, body: Body) -> Answer {
        let mut request = request.extension(axum::extract::ConnectInfo(
            std::net::SocketAddr::from(([192, 0, 2, 10], 40000)),
        ));
        if let Some(cookie) = &self.cookie {
            request = request.header(header::COOKIE, format!("__Host-stube_session={cookie}"));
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
        let body = response.into_body().collect().await.unwrap().to_bytes();
        Answer {
            status,
            location,
            csp,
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
        let mut form = url::form_urlencoded::Serializer::new(String::new());
        form.append_pair("csrf", &page.field("csrf"))
            .append_pair("request", &page.field("request"))
            .append_pair("decision", decision);
        if let Some(household) = household {
            form.append_pair("household", household);
        }
        self.send(
            Request::builder()
                .method(Method::POST)
                .uri("/oauth/authorize")
                .header(header::ORIGIN, ISSUER)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded"),
            Body::from(form.finish()),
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

/// Registers the dynamic client [`TOOL`].
pub async fn dynamic_client(fx: &Fixture) {
    insert_client(fx, TOOL, "dynamic", TOOL_REDIRECT).await;
}

/// Registers the first-party web client [`WEB`] on the instance's origin.
pub async fn web_client(fx: &Fixture) {
    insert_client(fx, WEB, "first_party", WEB_REDIRECT).await;
}

/// Seeds `stube-app` and `stube-cli`.
pub async fn app_client(fx: &Fixture) {
    stube_identity::oauth::clients::Clients::new(fx.db().clone(), fx.clock.clone())
        .seed_first_party()
        .await
        .unwrap();
}

async fn insert_client(fx: &Fixture, id: &str, kind: &str, redirect: &str) {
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
