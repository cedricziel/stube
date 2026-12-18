//! The backend-for-frontend (design D16): browser sign-in through identity's
//! authorization endpoint as the confidential client `stube-web`, and the web
//! sessions behind the `__Host-stube_web` cookie.

use std::sync::Arc;

use axum::Router;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, REFERRER_POLICY};
use http::{HeaderMap, HeaderValue, StatusCode};
use stube_db::Db;
use stube_identity::authn::throttle::Throttle;
use stube_identity::clock::Clock;
use stube_identity::web::WebTokenService;
use stube_sdk::TokenVerifier;
use stube_sdk::sealer::Sealer;
use url::Url;

use crate::serve::base_headers;

pub use api::WebSessions;
pub use sweeper::WebSessionSweeper;

mod api;
mod callback;
mod flow;
mod handoff;
mod login;
mod logout;
mod return_to;
mod session;
mod store;
mod sweeper;
mod switch;

/// The paths the BFF serves.
pub const PATHS: [&str; 7] = [
    "/bff/session",
    "/bff/login",
    "/bff/callback",
    "/bff/logout",
    "/bff/household",
    "/bff/handoff",
    "/bff/handoff/done",
];

const NO_STORE: HeaderValue = HeaderValue::from_static("no-store");

/// What the BFF needs once the core has started.
#[derive(Clone)]
#[non_exhaustive]
pub struct BffServices {
    /// The database.
    pub db: Db,
    /// The master key's sealer.
    pub sealer: Arc<dyn Sealer>,
    /// Identity's in-process token service for `stube-web`.
    pub tokens: WebTokenService,
    /// `server.public_url`.
    pub public_url: Url,
    /// The instance-enabled modules, whose scopes a household sign-in requests.
    pub modules: Vec<String>,
    /// The clock.
    pub clock: Arc<dyn Clock>,
    /// Verifies the bearer tokens of the General app's handoff requests.
    pub verifier: Arc<dyn TokenVerifier>,
    /// Counts the handoff codes issued per account.
    throttle: Throttle,
    /// The sessions' access tokens, shared by every clone.
    cache: Arc<api::TokenCache>,
}

impl std::fmt::Debug for BffServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BffServices")
            .field("public_url", &self.public_url.as_str())
            .field("modules", &self.modules)
            .finish_non_exhaustive()
    }
}

impl BffServices {
    /// The BFF's services.
    #[must_use]
    pub fn new(
        db: Db,
        sealer: Arc<dyn Sealer>,
        tokens: WebTokenService,
        public_url: Url,
        modules: Vec<String>,
        clock: Arc<dyn Clock>,
        verifier: Arc<dyn TokenVerifier>,
    ) -> Self {
        Self {
            throttle: Throttle::new(db.clone()),
            db,
            sealer,
            tokens,
            public_url,
            modules,
            clock,
            verifier,
            cache: Arc::default(),
        }
    }

    /// The public URL without a trailing slash, the issuer.
    fn origin(&self) -> &str {
        self.public_url.as_str().trim_end_matches('/')
    }
}

pub(crate) fn router(services: BffServices) -> Router {
    Router::new()
        .route("/bff/session", get(session::session))
        .route("/bff/login", get(login::login))
        .route("/bff/callback", get(callback::callback))
        .route("/bff/logout", post(logout::logout))
        .route("/bff/household", post(switch::switch))
        .route("/bff/handoff", post(handoff::create).get(handoff::redeem))
        .route("/bff/handoff/done", get(handoff::done))
        .with_state(Arc::new(services))
}

/// The cookies of a request, in order, as `(name, value)`.
fn cookies(headers: &HeaderMap) -> impl Iterator<Item = (&str, &str)> {
    headers
        .get_all(http::header::COOKIE)
        .into_iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| {
            let (name, value) = pair.trim().split_once('=')?;
            Some((name.trim(), value.trim()))
        })
}

/// The first non-empty value of cookie `name`, as the gateway picks it.
fn cookie<'h>(headers: &'h HeaderMap, name: &str) -> Option<&'h str> {
    cookies(headers)
        .find(|(n, value)| *n == name && !value.is_empty())
        .map(|(_, value)| value)
}

/// A `Set-Cookie` value for a `__Host-` cookie.
fn set_cookie(name: &str, value: &str, max_age: i64, same_site: &str) -> Option<HeaderValue> {
    HeaderValue::from_str(&format!(
        "{name}={value}; Path=/; Max-Age={max_age}; HttpOnly; Secure; SameSite={same_site}"
    ))
    .ok()
}

/// The headers every BFF answer carries: never stored, never framed.
fn page_headers(headers: &mut HeaderMap) {
    base_headers(headers);
    headers.insert(CACHE_CONTROL, NO_STORE);
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
}

/// An HTML page with `status`, under [`STATIC_CSP`] unless `headers`
/// carries a policy of its own.
fn html(status: StatusCode, mut headers: HeaderMap, body: String) -> Response {
    page_headers(&mut headers);
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers
        .entry(CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(STATIC_CSP));
    (status, headers, body).into_response()
}

/// `303 See Other` to `return_to`, a string [`return_to::validate_return_to`]
/// returned, exactly as it is.
fn see_other(mut headers: HeaderMap, return_to: &str) -> Response {
    page_headers(&mut headers);
    let location = HeaderValue::from_str(return_to)
        .unwrap_or_else(|_| HeaderValue::from_static(return_to::DEFAULT));
    headers.insert(http::header::LOCATION, location);
    (StatusCode::SEE_OTHER, headers).into_response()
}

/// An HTML page that fails closed: no script, no style, no form.
const STATIC_CSP: &str =
    "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// The page a sign-in that cannot start or finish shows.
fn failure_page(status: StatusCode, headers: HeaderMap, reason: Option<&'static str>) -> Response {
    let reason = reason.map_or(String::new(), |r| format!("<p>{r}</p>\n"));
    let body = format!(
        "<!doctype html>\n<html lang=\"en\">\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>Sign-in failed</title>\n<h1>Sign-in failed</h1>\n\
         <p>Stube could not sign you in.</p>\n{reason}\
         <p><a href=\"/bff/login\">Try again</a></p>\n</html>\n"
    );
    html(status, headers, body)
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt as _;
    use tower::ServiceExt as _;

    use super::*;

    #[tokio::test]
    async fn session_is_401_problem_without_a_web_cookie() {
        // A forged `__Host-stube_web` needs the store: `tests/bff_login.rs`.
        for cookie in [None, Some("__Host-stube_session=x")] {
            let mut request = http::Request::get("/bff/session");
            if let Some(cookie) = cookie {
                request = request.header("cookie", cookie);
            }
            let response = router(testing::services())
                .oneshot(request.body(axum::body::Body::empty()).unwrap())
                .await
                .unwrap();
            let (parts, body) = response.into_parts();
            assert_eq!(parts.status, StatusCode::UNAUTHORIZED, "{cookie:?}");
            assert_eq!(parts.headers["content-type"], "application/problem+json");
            assert_eq!(parts.headers["cache-control"], "no-store");
            assert_eq!(parts.headers["x-content-type-options"], "nosniff");
            assert_eq!(parts.headers["cross-origin-resource-policy"], "same-origin");
            let body = body.collect().await.unwrap().to_bytes();
            let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(problem["type"], "urn:stube:problem:unauthenticated");
            assert!(problem.get("csrf_token").is_none());
        }
    }
    #[test]
    fn callback_location_equals_validated_string() {
        for target in [
            "/app/files/folder/stube:files:folder:01J?sort=name&dir=asc",
            "/app/music?q=a%20b#now",
            "/app",
            "/",
        ] {
            let validated = return_to::validate_return_to(target);
            let response = see_other(HeaderMap::new(), validated);
            assert_eq!(response.status(), StatusCode::SEE_OTHER);
            assert_eq!(
                response.headers()[http::header::LOCATION].as_bytes(),
                target.as_bytes()
            );
        }
        let refused = see_other(
            HeaderMap::new(),
            return_to::validate_return_to("//evil.example"),
        );
        assert_eq!(refused.headers()[http::header::LOCATION], "/");
    }
}

#[cfg(test)]
pub(crate) mod testing {
    //! A BFF over a database that is never contacted.

    use std::sync::Arc;

    use stube_db::sealer::{KeyRing, PgSealer};
    use stube_db::{Db, DbSettings};
    use stube_identity::clock::ManualClock;
    use stube_identity::oauth::clients::Clients;
    use stube_identity::oauth::token::TokenEndpoint;
    use stube_identity::tokens::keys::SigningKeys;

    use super::BffServices;

    pub(crate) const NOW: i64 = 1_800_000_000;

    /// Knows no token.
    struct Unauthenticated;

    impl stube_sdk::TokenVerifier for Unauthenticated {
        fn verify<'a>(
            &'a self,
            _: &'a str,
        ) -> stube_sdk::BoxFuture<'a, Result<stube_sdk::Principal, stube_sdk::Problem>> {
            Box::pin(async {
                Err(stube_sdk::Problem::core(
                    stube_sdk::problem::CoreProblem::Unauthenticated,
                ))
            })
        }
    }

    pub(crate) fn services() -> BffServices {
        services_with_clock().0
    }

    pub(crate) fn services_with_clock() -> (BffServices, Arc<ManualClock>) {
        let db = Db::connect_lazy(&DbSettings {
            url: "postgres://nobody@127.0.0.1:1/none".into(),
            max_connections: 1,
            acquire_timeout: std::time::Duration::from_millis(10),
        })
        .unwrap();
        let (keys, _) = KeyRing::generate(1).unwrap();
        let sealer: Arc<dyn stube_sdk::sealer::Sealer> = Arc::new(PgSealer::new(keys));
        let clock = Arc::new(ManualClock::new(
            time::OffsetDateTime::from_unix_timestamp(NOW).unwrap(),
        ));
        let public_url: url::Url = "https://home.example/".parse().unwrap();
        let tokens = TokenEndpoint::new(
            db.clone(),
            Clients::new(db.clone(), clock.clone()),
            SigningKeys::new(db.clone(), sealer.clone(), clock.clone()),
            &public_url,
            clock.clone(),
        )
        .web_token_service();
        let services = BffServices::new(
            db,
            sealer,
            tokens,
            public_url,
            vec!["files".into(), "music".into()],
            clock.clone(),
            Arc::new(Unauthenticated),
        );
        (services, clock)
    }
}
