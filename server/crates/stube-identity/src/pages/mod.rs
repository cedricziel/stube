//! The server-rendered sign-in pages (the `authentication` spec, design.md
//! §10): askama templates, one stylesheet built from the design tokens, one
//! static script for WebAuthn, and no client framework.
//!
//! Every response carries a strict CSP with `frame-ancestors 'none'`. Every
//! request other than `GET`/`HEAD` needs an `Origin` equal to the origin of
//! `public_url`; session-bound forms also carry a CSRF token (`csrf`). A
//! restricted session (signed in with a recovery code) reaches only
//! `/account/security` and `/logout`.

pub mod csrf;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use askama::Template;
use axum::extract::{ConnectInfo, FromRequest, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use ipnet::IpNet;
use serde::Deserialize;
use serde_json::json;
use webauthn_rs::prelude::{PublicKeyCredential, Url, Uuid};

use crate::authn::ip::{ForwardedHeader, client_ip};
use crate::authn::login::{Login, LoginError};
use crate::authn::passkey::{CeremonyId, Passkeys};
use crate::authn::session::{Amr, NewSession, SESSION_COOKIE, Session, Sessions};
use crate::clock::Clock;

/// The pages' Content-Security-Policy: same-origin resources only, no
/// inline script or style, no framing.
pub const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; \
                       img-src 'self' data:; connect-src 'self'; form-action 'self'; \
                       frame-ancestors 'none'; base-uri 'none'; object-src 'none'";

/// The one generic message for every failed sign-in.
const FAILED: &str = "Those details did not sign you in. Check them and try again.";

const STYLESHEET: &str = concat!(
    include_str!("../../../../../web/packages/tokens/dist/tokens.css"),
    "\n",
    include_str!("../../static/pages.css")
);
const WEBAUTHN_JS: &str = include_str!("../../static/webauthn.js");

/// Where the pages run and how they find the client IP.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PagesConfig {
    /// `server.public_url`; its origin is the only accepted `Origin`.
    pub public_url: Url,
    /// `server.trusted_proxies`.
    pub trusted_proxies: Vec<IpNet>,
    /// `identity.forwarded_header`.
    pub forwarded_header: ForwardedHeader,
}

impl PagesConfig {
    /// Pages at `public_url` behind no proxy.
    #[must_use]
    pub fn new(public_url: Url) -> Self {
        Self {
            public_url,
            trusted_proxies: Vec::new(),
            forwarded_header: ForwardedHeader::default(),
        }
    }
}

struct Inner {
    config: PagesConfig,
    origin: String,
    sessions: Sessions,
    login: Login,
    passkeys: Passkeys,
    clock: Arc<dyn Clock>,
}

/// The sign-in pages.
#[derive(Clone)]
pub struct Pages(Arc<Inner>);

impl std::fmt::Debug for Pages {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pages")
            .field("origin", &self.0.origin)
            .finish_non_exhaustive()
    }
}

impl Pages {
    /// The pages over these services.
    #[must_use]
    pub fn new(
        config: PagesConfig,
        sessions: Sessions,
        login: Login,
        passkeys: Passkeys,
        clock: Arc<dyn Clock>,
    ) -> Self {
        let origin = config.public_url.origin().ascii_serialization();
        Self(Arc::new(Inner {
            config,
            origin,
            sessions,
            login,
            passkeys,
            clock,
        }))
    }

    /// The routes of the pages, with their security layers.
    pub fn router(&self) -> Router {
        Router::new()
            .route("/login", get(login_page))
            .route("/login/password", get(password_page).post(password_sign_in))
            .route("/login/recovery", get(recovery_page).post(recovery_sign_in))
            .route("/login/passkey/start", post(passkey_start))
            .route("/login/passkey/finish", post(passkey_finish))
            .route("/logout", post(logout))
            .route("/account/security", get(account_security))
            .route("/static/stube.css", get(stylesheet))
            .route("/static/webauthn.js", get(script))
            .layer(middleware::from_fn_with_state(self.clone(), session_gate))
            .layer(middleware::from_fn_with_state(self.clone(), origin_check))
            .layer(middleware::from_fn(security_headers))
            .with_state(self.clone())
    }

    /// The live session the request's cookie names, if any; `Err` when it
    /// could not be read (logged), which callers must not treat as "none".
    async fn session(&self, headers: &HeaderMap) -> Result<Option<Session>, ()> {
        let Some(cookie) = session_cookie(headers) else {
            return Ok(None);
        };
        self.0.sessions.lookup(&cookie).await.map_err(|error| {
            tracing::error!(%error, "could not read a browser session");
        })
    }

    /// The client IP of `request` (design.md §7). `None` (logged) when the
    /// listener did not record the TCP peer: without it every client would
    /// share one throttle bucket, so the request must be refused.
    fn request_ip(&self, request: &Request) -> Option<IpAddr> {
        let Some(peer) = request.extensions().get::<ConnectInfo<SocketAddr>>() else {
            tracing::error!(
                "the listener records no client address (ConnectInfo); refusing a sign-in request"
            );
            return None;
        };
        Some(client_ip(
            peer.0.ip(),
            request.headers(),
            &self.0.config.trusted_proxies,
            self.0.config.forwarded_header,
        ))
    }

    /// Starts a session after a successful sign-in and returns its
    /// `Set-Cookie` value.
    async fn start_session(
        &self,
        account: stube_sdk::AccountId,
        amr: Vec<Amr>,
        restricted: bool,
        ip: IpAddr,
        headers: &HeaderMap,
    ) -> Option<HeaderValue> {
        let user_agent = headers
            .get(header::USER_AGENT)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let created = self
            .0
            .sessions
            .create(NewSession {
                account,
                restricted,
                amr,
                auth_time: self.0.clock.now(),
                ip: Some(ip),
                user_agent,
            })
            .await;
        match created {
            Ok((token, _)) => {
                // The new session replaces the browser's previous one, ended
                // only once the replacement exists, so a failure keeps the
                // working session.
                if let Some(previous) = session_cookie(headers)
                    && let Err(error) = self.0.sessions.end(&previous).await
                {
                    tracing::warn!(%error, "could not end the previous browser session");
                }
                Some(Sessions::cookie(&token))
            }
            Err(error) => {
                tracing::error!(%error, "could not start a browser session");
                None
            }
        }
    }

    /// Starts a session and redirects to `to` with its cookie.
    async fn signed_in(
        &self,
        account: stube_sdk::AccountId,
        amr: Vec<Amr>,
        restricted: bool,
        ip: IpAddr,
        headers: &HeaderMap,
        to: &str,
    ) -> Response {
        match self
            .start_session(account, amr, restricted, ip, headers)
            .await
        {
            Some(cookie) => ([(header::SET_COOKIE, cookie)], Redirect::to(to)).into_response(),
            None => unavailable(),
        }
    }
}

/// The value of the session cookie in `headers`, if any.
fn session_cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|pair| {
            let (name, value) = pair.trim().split_once('=')?;
            (name == SESSION_COOKIE).then(|| value.to_owned())
        })
}

fn render(template: &impl Template, status: StatusCode) -> Response {
    match template.render() {
        Ok(html) => (status, Html(html)).into_response(),
        Err(error) => {
            tracing::error!(%error, "could not render a page");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

fn message(status: StatusCode, title: &str, detail: &str) -> Response {
    render(
        &MessagePage {
            title: title.into(),
            detail: detail.into(),
        },
        status,
    )
}

fn unavailable() -> Response {
    message(
        StatusCode::SERVICE_UNAVAILABLE,
        "Sign-in is unavailable",
        "Stube could not finish this right now. Try again in a moment.",
    )
}

/// The page shown while a bucket is full, with `Retry-After`.
fn rate_limited(limited: &crate::authn::throttle::RateLimited) -> Response {
    let mut response = message(
        StatusCode::TOO_MANY_REQUESTS,
        "Too many attempts",
        "Wait a few minutes, then try again.",
    );
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, limited.retry_after_header());
    response
}

/// Adds the security headers to every response.
async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CSP),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("same-origin"),
    );
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    response
}

/// Refuses every non-`GET`/`HEAD` request whose `Origin` is not the origin
/// of `public_url`.
async fn origin_check(State(pages): State<Pages>, request: Request, next: Next) -> Response {
    if matches!(*request.method(), Method::GET | Method::HEAD) {
        return next.run(request).await;
    }
    let same_origin = request
        .headers()
        .get(header::ORIGIN)
        .is_some_and(|origin| origin.as_bytes() == pages.0.origin.as_bytes());
    if same_origin {
        next.run(request).await
    } else {
        message(
            StatusCode::FORBIDDEN,
            "Request refused",
            "This form was not sent from this Stube.",
        )
    }
}

/// Sends a restricted session to `/account/security` from every other page.
async fn session_gate(State(pages): State<Pages>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let allowed = path == "/account/security"
        || path.starts_with("/account/security/")
        || path == "/logout"
        || path.starts_with("/static/");
    if !allowed {
        match pages.session(request.headers()).await {
            Ok(Some(session)) if session.restricted => {
                return Redirect::to("/account/security").into_response();
            }
            Ok(_) => {}
            // Fail closed: an unreadable session must not pass the gate.
            Err(()) => return unavailable(),
        }
    }
    next.run(request).await
}

#[derive(Template)]
#[template(path = "login.html")]
struct LoginPage {
    message: Option<String>,
}

#[derive(Template)]
#[template(path = "login_password.html")]
struct PasswordPage {
    message: Option<String>,
    username: String,
}

#[derive(Template)]
#[template(path = "login_recovery.html")]
struct RecoveryPage {
    message: Option<String>,
}

#[derive(Template)]
#[template(path = "account_security.html")]
struct AccountSecurityPage {
    restricted: bool,
    logout_csrf: String,
}

#[derive(Template)]
#[template(path = "message.html")]
struct MessagePage {
    title: String,
    detail: String,
}

async fn login_page() -> Response {
    render(&LoginPage { message: None }, StatusCode::OK)
}

#[derive(Deserialize)]
struct UsernameQuery {
    #[serde(default)]
    username: String,
}

async fn password_page(Query(query): Query<UsernameQuery>) -> Response {
    render(
        &PasswordPage {
            message: None,
            username: query.username.chars().take(256).collect(),
        },
        StatusCode::OK,
    )
}

async fn recovery_page() -> Response {
    render(&RecoveryPage { message: None }, StatusCode::OK)
}

fn asset(content_type: &'static str, body: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        body,
    )
        .into_response()
}

async fn stylesheet() -> Response {
    asset("text/css; charset=utf-8", STYLESHEET)
}

async fn script() -> Response {
    asset("text/javascript; charset=utf-8", WEBAUTHN_JS)
}

#[derive(Deserialize)]
struct PasswordForm {
    username: String,
    password: String,
    code: String,
}

async fn password_sign_in(State(pages): State<Pages>, request: Request) -> Response {
    let Some(ip) = pages.request_ip(&request) else {
        return unavailable();
    };
    let headers = request.headers().clone();
    let Ok(Form(form)) = Form::<PasswordForm>::from_request(request, &()).await else {
        return render(
            &PasswordPage {
                message: Some(FAILED.into()),
                username: String::new(),
            },
            StatusCode::BAD_REQUEST,
        );
    };
    match pages
        .0
        .login
        .password(&form.username, &form.password, &form.code, ip)
        .await
    {
        Ok(account) => {
            pages
                .signed_in(account, vec![Amr::Pwd, Amr::Otp], false, ip, &headers, "/")
                .await
        }
        Err(LoginError::Failed) => render(
            &PasswordPage {
                message: Some(FAILED.into()),
                username: String::new(),
            },
            StatusCode::UNAUTHORIZED,
        ),
        Err(LoginError::RateLimited(limited)) => rate_limited(&limited),
        Err(error) => {
            tracing::error!(%error, "password sign-in failed");
            unavailable()
        }
    }
}

#[derive(Deserialize)]
struct RecoveryForm {
    username: String,
    code: String,
}

async fn recovery_sign_in(State(pages): State<Pages>, request: Request) -> Response {
    let Some(ip) = pages.request_ip(&request) else {
        return unavailable();
    };
    let headers = request.headers().clone();
    let Ok(Form(form)) = Form::<RecoveryForm>::from_request(request, &()).await else {
        return render(
            &RecoveryPage {
                message: Some(FAILED.into()),
            },
            StatusCode::BAD_REQUEST,
        );
    };
    match pages.0.login.recovery(&form.username, &form.code, ip).await {
        Ok(account) => {
            pages
                .signed_in(
                    account,
                    vec![Amr::Rec],
                    true,
                    ip,
                    &headers,
                    "/account/security",
                )
                .await
        }
        Err(LoginError::Failed) => render(
            &RecoveryPage {
                message: Some(FAILED.into()),
            },
            StatusCode::UNAUTHORIZED,
        ),
        Err(LoginError::RateLimited(limited)) => rate_limited(&limited),
        Err(error) => {
            tracing::error!(%error, "recovery sign-in failed");
            unavailable()
        }
    }
}

fn json_error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "message": message }))).into_response()
}

fn json_rate_limited(limited: &crate::authn::throttle::RateLimited) -> Response {
    let mut response = json_error(
        StatusCode::TOO_MANY_REQUESTS,
        "Too many attempts. Wait a few minutes, then try again.",
    );
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, limited.retry_after_header());
    response
}

fn json_unavailable(error: &dyn std::fmt::Display) -> Response {
    tracing::error!(%error, "passkey sign-in failed");
    json_error(
        StatusCode::SERVICE_UNAVAILABLE,
        "Passkey sign-in is unavailable.",
    )
}

async fn passkey_start(State(pages): State<Pages>, request: Request) -> Response {
    let Some(ip) = pages.request_ip(&request) else {
        return json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Passkey sign-in is unavailable.",
        );
    };
    match pages.0.login.passkey_start(ip).await {
        Ok(()) => {}
        Err(LoginError::RateLimited(limited)) => return json_rate_limited(&limited),
        Err(error) => return json_unavailable(&error),
    }
    match pages.0.passkeys.start_authentication().await {
        Ok((ceremony, options)) => {
            Json(json!({ "ceremony": ceremony.uuid(), "options": options })).into_response()
        }
        Err(error) => json_unavailable(&error),
    }
}

#[derive(Deserialize)]
struct PasskeyFinish {
    ceremony: Uuid,
    credential: PublicKeyCredential,
}

async fn passkey_finish(State(pages): State<Pages>, request: Request) -> Response {
    let Some(ip) = pages.request_ip(&request) else {
        return json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Passkey sign-in is unavailable.",
        );
    };
    let headers = request.headers().clone();
    let Ok(Json(finish)) = Json::<PasskeyFinish>::from_request(request, &()).await else {
        return json_error(StatusCode::BAD_REQUEST, "That passkey did not sign you in.");
    };
    let attempt = match pages.0.login.passkey_attempt(ip).await {
        Ok(attempt) => attempt,
        Err(LoginError::RateLimited(limited)) => return json_rate_limited(&limited),
        Err(error) => return json_unavailable(&error),
    };
    let account = match pages
        .0
        .passkeys
        .finish_authentication(CeremonyId::from_uuid(finish.ceremony), &finish.credential)
        .await
    {
        Ok(account) => account,
        Err(crate::authn::passkey::PasskeyError::LoginFailed) => {
            return json_error(
                StatusCode::UNAUTHORIZED,
                "That passkey did not sign you in.",
            );
        }
        Err(error) => return json_unavailable(&error),
    };
    pages.0.login.passkey_succeeded(attempt).await;
    match pages
        .start_session(account, vec![Amr::Hwk], false, ip, &headers)
        .await
    {
        Some(cookie) => (
            [(header::SET_COOKIE, cookie)],
            Json(json!({ "redirect": "/" })),
        )
            .into_response(),
        None => json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "Passkey sign-in is unavailable.",
        ),
    }
}

#[derive(Deserialize)]
struct CsrfForm {
    #[serde(default)]
    csrf: String,
}

async fn logout(
    State(pages): State<Pages>,
    headers: HeaderMap,
    Form(form): Form<CsrfForm>,
) -> Response {
    let session = match pages.session(&headers).await {
        Ok(Some(session)) => session,
        // No live session: still drop whatever cookie the browser holds.
        Ok(None) => {
            return (
                [(header::SET_COOKIE, Sessions::clear_cookie())],
                Redirect::to("/login"),
            )
                .into_response();
        }
        Err(()) => return unavailable(),
    };
    if !csrf::verify(session.csrf_secret(), "logout", &form.csrf) {
        return message(
            StatusCode::FORBIDDEN,
            "Request refused",
            "This form has expired. Reload the page and try again.",
        );
    }
    if let Some(cookie) = session_cookie(&headers)
        && let Err(error) = pages.0.sessions.end(&cookie).await
    {
        tracing::error!(%error, "could not end a browser session");
        return unavailable();
    }
    (
        [(header::SET_COOKIE, Sessions::clear_cookie())],
        Redirect::to("/login"),
    )
        .into_response()
}

async fn account_security(State(pages): State<Pages>, headers: HeaderMap) -> Response {
    let session = match pages.session(&headers).await {
        Ok(Some(session)) => session,
        Ok(None) => return Redirect::to("/login").into_response(),
        Err(()) => return unavailable(),
    };
    render(
        &AccountSecurityPage {
            restricted: session.restricted,
            logout_csrf: csrf::token(session.csrf_secret(), "logout"),
        },
        StatusCode::OK,
    )
}
