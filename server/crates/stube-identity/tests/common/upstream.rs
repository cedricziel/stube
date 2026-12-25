//! A mock upstream `OpenID` Provider, answering in memory in place of the
//! guarded outbound client.

#![expect(clippy::unwrap_used, reason = "fixtures fail the test by panicking")]

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum::body::Body;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use serde_json::{Value, json};
use stube_identity::egress::{EgressError, Fetched};
use stube_identity::federation::Upstream;
use stube_identity::federation::flow::Federation;
use stube_identity::federation::providers::{NewProvider, Provider, ProviderSettings, Providers};
use stube_identity::oauth::cimd::FetchFuture;
use tower::ServiceExt;
use url::Url;

use super::{Fixture, authenticator};

/// The mock provider's issuer, in the per-client form Kanidm uses.
pub const UPSTREAM_ISSUER: &str = "https://idm.example/oauth2/openid/stube";
/// Stube's client ID there.
pub const UPSTREAM_CLIENT: &str = "stube";
/// Stube's client secret there.
pub const UPSTREAM_SECRET: &str = "s3cret:with/specials";

/// The mock provider: documents by URL, and the answer of its token endpoint.
#[derive(Debug, Default)]
pub struct MockUpstream {
    documents: Mutex<HashMap<String, Value>>,
    claims: Mutex<Option<Value>>,
    posted: Mutex<Vec<Posted>>,
    fetched: AtomicUsize,
}

/// A request to the token endpoint.
#[derive(Debug, Clone)]
pub struct Posted {
    /// The form fields.
    pub form: HashMap<String, String>,
    /// The `Authorization` header.
    pub authorization: Option<String>,
}

fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

fn signing_key() -> SigningKey {
    SigningKey::from_slice(&[7; 32]).unwrap()
}

impl MockUpstream {
    /// A provider serving its discovery document at [`UPSTREAM_ISSUER`].
    #[must_use]
    pub fn new() -> Arc<Self> {
        let mock = Arc::new(Self::default());
        mock.serve_discovery(UPSTREAM_ISSUER, &json!({}));
        let point = signing_key().verifying_key().to_sec1_point(false);
        let point = point.as_bytes();
        mock.serve(
            &format!("{UPSTREAM_ISSUER}/public_key.jwk"),
            json!({ "keys": [{
                "kty": "EC", "crv": "P-256", "alg": "ES256", "use": "sig", "kid": "k",
                "x": b64(&point[1..33]), "y": b64(&point[33..65]),
            }] }),
        );
        mock
    }

    /// Redeems the next codes for an ID token with `claims`.
    pub fn vouch(&self, claims: Value) {
        *self.claims.lock().unwrap() = Some(claims);
    }

    /// The requests the token endpoint got.
    pub fn posted(&self) -> Vec<Posted> {
        self.posted.lock().unwrap().clone()
    }

    /// How many documents were fetched.
    pub fn fetched(&self) -> usize {
        self.fetched.load(Ordering::Relaxed)
    }

    /// Serves `document` at `url`.
    pub fn serve(&self, url: &str, document: Value) {
        self.documents
            .lock()
            .unwrap()
            .insert(url.to_owned(), document);
    }

    /// Serves a discovery document at `issuer`, with `overrides` on top.
    pub fn serve_discovery(&self, issuer: &str, overrides: &Value) {
        let mut document = json!({
            "issuer": issuer,
            "authorization_endpoint": "https://idm.example/ui/oauth2",
            "token_endpoint": "https://idm.example/oauth2/token",
            "jwks_uri": format!("{issuer}/public_key.jwk"),
            "token_endpoint_auth_methods_supported": ["client_secret_basic", "client_secret_post"],
        });
        for (name, value) in overrides.as_object().unwrap() {
            document[name] = value.clone();
        }
        self.serve(
            &format!("{issuer}/.well-known/openid-configuration"),
            document,
        );
    }
}

impl Upstream for MockUpstream {
    fn get<'a>(&'a self, url: &'a Url) -> FetchFuture<'a> {
        self.fetched.fetch_add(1, Ordering::Relaxed);
        Box::pin(async move {
            let documents = self.documents.lock().unwrap();
            let document = documents
                .get(url.as_str())
                .ok_or(EgressError::Status(404))?;
            Ok(Fetched::new(document.to_string().into_bytes(), None))
        })
    }

    fn post_form<'a>(
        &'a self,
        _: &'a Url,
        form: String,
        authorization: Option<&'a str>,
    ) -> FetchFuture<'a> {
        Box::pin(async move {
            self.posted.lock().unwrap().push(Posted {
                form: url::form_urlencoded::parse(form.as_bytes())
                    .into_owned()
                    .collect(),
                authorization: authorization.map(str::to_owned),
            });
            let claims = self.claims.lock().unwrap();
            let claims = claims.as_ref().ok_or(EgressError::Status(400))?;
            let input = format!(
                "{}.{}",
                b64(br#"{"alg":"ES256","kid":"k"}"#),
                b64(claims.to_string().as_bytes())
            );
            let signature: Signature = signing_key().sign(input.as_bytes());
            let token = format!("{input}.{}", b64(&signature.to_bytes()));
            Ok(Fetched::new(
                json!({ "id_token": token }).to_string().into_bytes(),
                None,
            ))
        })
    }
}

/// The provider `kanidm` at [`UPSTREAM_ISSUER`].
#[must_use]
pub fn new_provider() -> NewProvider {
    NewProvider {
        slug: "kanidm".into(),
        display_name: "Kanidm".into(),
        issuer: UPSTREAM_ISSUER.into(),
        settings: ProviderSettings {
            client_id: UPSTREAM_CLIENT.into(),
            client_secret: Some(UPSTREAM_SECRET.to_owned().into()),
            scopes: ["openid", "profile", "email"].map(str::to_owned).into(),
            enabled: true,
            allow_account_creation: false,
            trusted_for_auto_join: false,
        },
    }
}

impl Fixture {
    /// The provider service on this database, reaching `upstream`.
    #[must_use]
    pub fn providers(&self, upstream: &Arc<MockUpstream>) -> Providers {
        self.federation(upstream).providers().clone()
    }

    /// The provider `kanidm`, added.
    pub async fn kanidm(&self, upstream: &Arc<MockUpstream>) -> Provider {
        self.providers(upstream)
            .create(new_provider())
            .await
            .unwrap()
    }

    /// Upstream sign-in reaching `upstream`.
    #[must_use]
    pub fn federation(&self, upstream: &Arc<MockUpstream>) -> Federation {
        Federation::new(
            self.db().clone(),
            self.sealer.clone(),
            upstream.clone(),
            authenticator::ORIGIN.parse().unwrap(),
            self.clock.clone(),
        )
    }

    /// Links `sub` at the provider to `account` directly.
    pub async fn linked(&self, provider: &Provider, account: stube_sdk::AccountId, sub: &str) {
        let mut tx = self.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.federated_identities \
               (id, account_id, provider_id, iss, sub, email, linked_at) \
             VALUES ($1, $2, $3, $4, $5, 'alice@idm.example', now())",
        )
        .bind(uuid::Uuid::now_v7())
        .bind(account)
        .bind(provider.id)
        .bind(&provider.issuer)
        .bind(sub)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}

/// A browser with a cookie jar on the sign-in pages.
#[derive(Debug, Clone)]
pub struct Visitor {
    pages: axum::Router,
    /// The cookies it holds.
    pub cookies: HashMap<String, String>,
    /// The names of those a page set, oldest first: the order a browser
    /// sends them in.
    order: Vec<String>,
    /// The `Sec-Fetch-Mode` it sends; older browsers send none.
    pub fetch_mode: Option<&'static str>,
    /// The `Sec-Fetch-Dest` it sends; older browsers send none.
    pub fetch_dest: Option<&'static str>,
}

/// What a page answered.
#[derive(Debug)]
pub struct Page {
    /// The status.
    pub status: StatusCode,
    /// The redirect, if any.
    pub location: Option<String>,
    /// The body.
    pub body: String,
}

impl Page {
    /// The query parameter `name` of the redirect.
    #[must_use]
    pub fn param(&self, name: &str) -> Option<String> {
        Url::parse(self.location.as_deref()?)
            .unwrap()
            .query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    }

    /// The value of the hidden form field `name`.
    #[must_use]
    pub fn field(&self, name: &str) -> String {
        let marker = format!("name=\"{name}\" value=\"");
        let start = self.body.find(&marker).unwrap() + marker.len();
        self.body[start..].split('"').next().unwrap().to_owned()
    }
}

impl Visitor {
    /// A browser without cookies on the pages of `fx`, with sign-in through
    /// `upstream`.
    #[must_use]
    pub fn new(fx: &Fixture, upstream: &Arc<MockUpstream>) -> Self {
        Self {
            pages: fx.pages_with(Some(fx.federation(upstream))),
            cookies: HashMap::new(),
            order: Vec::new(),
            fetch_mode: None,
            fetch_dest: None,
        }
    }

    /// Another browser on the same pages.
    #[must_use]
    pub fn elsewhere(&self) -> Self {
        Self {
            pages: self.pages.clone(),
            cookies: HashMap::new(),
            order: Vec::new(),
            fetch_mode: self.fetch_mode,
            fetch_dest: self.fetch_dest,
        }
    }

    /// `GET uri`.
    pub async fn get(&mut self, uri: &str) -> Page {
        self.send(Method::GET, uri, String::new()).await
    }

    /// Posts `form` to `uri` from the pages' own origin.
    pub async fn post(&mut self, uri: &str, form: &[(&str, &str)]) -> Page {
        let form = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(form)
            .finish();
        self.send(Method::POST, uri, form).await
    }

    async fn send(&mut self, method: Method, uri: &str, form: String) -> Page {
        let set = self.cookies.keys().filter(|n| !self.order.contains(n));
        let jar: Vec<String> = set
            .chain(&self.order)
            .filter_map(|name| Some(format!("{name}={}", self.cookies.get(name)?)))
            .collect();
        let mut request = Request::builder();
        if let Some(mode) = self.fetch_mode {
            request = request.header("sec-fetch-mode", mode);
        }
        if let Some(dest) = self.fetch_dest {
            request = request.header("sec-fetch-dest", dest);
        }
        let request = request
            .method(method)
            .uri(uri)
            .header(header::COOKIE, jar.join("; "))
            .header(header::ORIGIN, authenticator::ORIGIN)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .extension(axum::extract::ConnectInfo(std::net::SocketAddr::from((
                [192, 0, 2, 10],
                40000,
            ))))
            .body(Body::from(form))
            .unwrap();
        let response = self.pages.clone().oneshot(request).await.unwrap();
        for cookie in response.headers().get_all(header::SET_COOKIE) {
            let cookie = cookie.to_str().unwrap();
            let (name, value) = cookie.split(';').next().unwrap().split_once('=').unwrap();
            assert!(
                cookie.ends_with("Max-Age=0") == value.is_empty()
                    && cookie.contains("; Path=/; Secure; HttpOnly; SameSite=Lax; "),
                "{cookie}"
            );
            if value.is_empty() {
                self.cookies.remove(name);
                self.order.retain(|held| held != name);
            } else {
                if !self.cookies.contains_key(name) {
                    self.order.push(name.to_owned());
                }
                self.cookies.insert(name.to_owned(), value.to_owned());
            }
        }
        let status = response.status();
        let location = response
            .headers()
            .get(header::LOCATION)
            .map(|value| value.to_str().unwrap().to_owned());
        let body = response.into_body().collect().await.unwrap().to_bytes();
        Page {
            status,
            location,
            body: String::from_utf8(body.to_vec()).unwrap(),
        }
    }
}

/// The callback URI answering the redirect `sent` to the provider, once the
/// provider vouches for `sub` with `overrides` on top of the usual claims.
#[must_use]
pub fn answer(
    fx: &Fixture,
    upstream: &MockUpstream,
    sent: &Page,
    sub: &str,
    overrides: &Value,
) -> String {
    let now = fx.now().unix_timestamp();
    let mut claims = json!({
        "iss": UPSTREAM_ISSUER, "aud": UPSTREAM_CLIENT, "sub": sub, "exp": now + 600,
        "auth_time": now, "nonce": sent.param("nonce").unwrap(),
        "preferred_username": "alice@idm.example", "email": "alice@idm.example",
    });
    for (name, value) in overrides.as_object().unwrap() {
        claims[name] = value.clone();
    }
    upstream.vouch(claims);
    format!(
        "/login/federated/kanidm/callback?code=c0de&state={}",
        sent.param("state").unwrap()
    )
}
