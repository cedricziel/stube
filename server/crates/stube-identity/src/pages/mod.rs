//! The server-rendered sign-in pages (the `authentication` spec, design.md
//! §10): askama templates, one stylesheet built from the design tokens, one
//! static script for WebAuthn, and no client framework.
//!
//! Every response carries a strict CSP with `frame-ancestors 'none'`. Every
//! request other than `GET`/`HEAD` needs an `Origin` equal to the origin of
//! `public_url`; session-bound forms also carry a CSRF token (`csrf`). A
//! restricted session (signed in with a recovery code) reaches only
//! `/account/security` and `/logout`, and `/device-setup`, which uses no session.

pub(crate) mod app_links;
mod authorize;
pub mod csrf;
mod device;
mod device_setup;
mod federation;
mod invite;
mod resume;
#[cfg(test)]
mod tests;
mod texts;

use std::net::IpAddr;
use std::sync::Arc;
use std::sync::LazyLock;

use askama::Template;
use axum::extract::rejection::QueryRejection;
use axum::extract::{FromRequest, Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use qrcode::QrCode;
use serde::Deserialize;
use serde_json::json;
use webauthn_rs::prelude::{PublicKeyCredential, RegisterPublicKeyCredential, Url, Uuid};

use crate::accounts::Language;
use crate::accounts::{AccountError, Accounts};
use crate::authn::ip::ClientIpConfig;
use crate::authn::login::{Login, LoginError};
use crate::authn::passkey::{CeremonyId, Passkeys};
use crate::authn::passkey::{PasskeyError, PasskeyId};
use crate::authn::password::PasswordError;
use crate::authn::session::{Amr, NewSession, SESSION_COOKIE, Session, Sessions};
use crate::authn::totp::TotpSecret;
use crate::bootstrap::{Bootstrap, BootstrapError, FirstAdmin};
use crate::clock::Clock;
use crate::oauth::token::device::DeviceGrants;
use stube_sdk::sealer::Sealer;
use texts::Texts;

/// The pages' Content-Security-Policy: same-origin resources only, no
/// inline script or style, no framing.
pub const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; \
                       img-src 'self' data:; connect-src 'self'; form-action 'self'; \
                       frame-ancestors 'none'; base-uri 'none'; object-src 'none'";

/// The tokens, their typeface and the pages' own rules. The typeface's files are served
/// beside it, so its addresses lose the `../` they have in the token package.
static STYLESHEET: LazyLock<String> = LazyLock::new(|| {
    // A data address, which the policy allows for images, so the mark needs no route.
    let mark = format!(
        ".mark {{ background-image: url(data:image/svg+xml;base64,{}); }}",
        base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            include_str!("../../../../../docs/design/stube-mark-candidate.svg")
        )
    );
    [
        include_str!("../../../../../web/packages/tokens/dist/tokens.css"),
        &include_str!("../../../../../web/packages/tokens/dist/fonts.css")
            .replace("url(\"../fonts/", "url(\"fonts/"),
        include_str!("../../static/pages.css"),
        &mark,
    ]
    .join("\n")
});

macro_rules! font {
    ($name:literal) => {
        (
            $name,
            include_bytes!(concat!("../../../../../web/packages/tokens/fonts/", $name)),
        )
    };
}
const FONTS: [(&str, &[u8]); 3] = [
    font!("atkinson-hyperlegible-next-latin.woff2"),
    font!("atkinson-hyperlegible-next-latin-ext.woff2"),
    font!("atkinson-hyperlegible-mono-latin.woff2"),
];
const WEBAUTHN_JS: &str = include_str!("../../static/webauthn.js");
const CODES_JS: &str = include_str!("../../static/codes.js");

/// Where the pages run and how they find the client IP.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PagesConfig {
    /// `server.public_url`; its origin is the only accepted `Origin`.
    pub public_url: Url,
    /// How the client IP is found.
    pub client_ip: ClientIpConfig,
}

impl PagesConfig {
    /// Pages at `public_url` behind no proxy.
    #[must_use]
    pub fn new(public_url: Url) -> Self {
        Self {
            public_url,
            client_ip: ClientIpConfig::default(),
        }
    }
}

/// The services the pages call.
#[derive(Clone)]
#[non_exhaustive]
pub struct PageServices {
    /// Browser sessions.
    pub sessions: Sessions,
    /// Throttled sign-in, with the password and recovery-code services.
    pub login: Login,
    /// Passkeys.
    pub passkeys: Passkeys,
    /// Accounts.
    pub accounts: Accounts,
    /// Seals the TOTP secret of an enrolment form between page and submit.
    pub sealer: Arc<dyn Sealer>,
    /// The first-run bootstrap behind `/setup`.
    pub bootstrap: Bootstrap,
    /// The time source.
    pub clock: Arc<dyn Clock>,
    /// The authorization endpoint's rules; without them
    /// `/oauth/authorize` is not found.
    pub authorizer: Option<crate::oauth::authorize::Authorizer>,
    /// Invitations; without them `/invite/{token}` is not found.
    pub invitations: Option<crate::invitations::Invitations>,
    /// Upstream sign-in; without it `/login/federated/{slug}` is not found.
    pub federation: Option<crate::federation::flow::Federation>,
    /// Device setup links; without them none can be redeemed.
    pub device_setups: Option<crate::device_setup::DeviceSetups>,
    /// Devices that sign in with a code; without them `/device` is not found.
    pub devices: Option<DeviceGrants>,
}

impl std::fmt::Debug for PageServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageServices").finish_non_exhaustive()
    }
}

impl PageServices {
    /// The services the pages call.
    #[must_use]
    pub fn new(
        sessions: Sessions,
        login: Login,
        passkeys: Passkeys,
        accounts: Accounts,
        sealer: Arc<dyn Sealer>,
        bootstrap: Bootstrap,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            sessions,
            login,
            passkeys,
            accounts,
            sealer,
            bootstrap,
            clock,
            authorizer: None,
            invitations: None,
            federation: None,
            device_setups: None,
            devices: None,
        }
    }

    /// The same services serving `/oauth/authorize` through `authorizer`.
    #[must_use]
    pub fn with_authorizer(mut self, authorizer: crate::oauth::authorize::Authorizer) -> Self {
        self.authorizer = Some(authorizer);
        self
    }

    /// The same services with sign-in through upstream providers.
    #[must_use]
    pub fn with_federation(mut self, federation: crate::federation::flow::Federation) -> Self {
        self.federation = Some(federation);
        self
    }

    /// The same services serving `/device-setup` through `setups`.
    #[must_use]
    pub fn with_device_setups(mut self, setups: crate::device_setup::DeviceSetups) -> Self {
        self.device_setups = Some(setups);
        self
    }

    /// The same services serving `/device` through `devices`.
    #[must_use]
    pub fn with_devices(mut self, devices: DeviceGrants) -> Self {
        self.devices = Some(devices);
        self
    }

    /// The same services serving `/invite/{token}` through `invitations`.
    #[must_use]
    pub fn with_invitations(mut self, invitations: crate::invitations::Invitations) -> Self {
        self.invitations = Some(invitations);
        self
    }
}

struct Inner {
    config: PagesConfig,
    origin: String,
    sessions: Sessions,
    login: Login,
    passkeys: Passkeys,
    accounts: Accounts,
    sealer: Arc<dyn Sealer>,
    bootstrap: Bootstrap,
    clock: Arc<dyn Clock>,
    authorizer: Option<crate::oauth::authorize::Authorizer>,
    invitations: Option<crate::invitations::Invitations>,
    federation: Option<crate::federation::flow::Federation>,
    device_setups: Option<crate::device_setup::DeviceSetups>,
    devices: Option<DeviceGrants>,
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
    pub fn new(config: PagesConfig, services: PageServices) -> Self {
        let origin = config.public_url.origin().ascii_serialization();
        let PageServices {
            sessions,
            login,
            passkeys,
            accounts,
            sealer,
            bootstrap,
            clock,
            authorizer,
            invitations,
            federation,
            device_setups,
            devices,
        } = services;
        Self(Arc::new(Inner {
            config,
            origin,
            sessions,
            login,
            passkeys,
            accounts,
            sealer,
            bootstrap,
            clock,
            authorizer,
            invitations,
            federation,
            device_setups,
            devices,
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
            .route("/login/federated/{slug}", get(federation::start))
            .route(
                "/login/federated/{slug}/callback",
                get(federation::callback),
            )
            .route("/logout", post(logout))
            .route("/setup", get(setup_page).post(setup_submit))
            .route("/invite/{token}", get(invite::page).post(invite::submit))
            .route("/invite/{token}/passkey/start", post(invite::passkey_start))
            .route(
                "/invite/{token}/passkey/finish",
                post(invite::passkey_finish),
            )
            .route("/recover/{token}", get(recover_page).post(recover))
            .route(
                "/device-setup",
                get(device_setup::page).post(device_setup::redeem),
            )
            .route("/device", get(device::page).post(device::enter))
            .route("/device/decision", post(device::decide))
            .route("/device-setup/details", post(device_setup::details))
            .route("/account/security", get(account_security))
            .route(
                "/account/security/passkeys/start",
                post(passkey_register_start),
            )
            .route(
                "/account/security/passkeys/finish",
                post(passkey_register_finish),
            )
            .route(
                "/account/security/passkeys/{id}/delete",
                post(passkey_delete),
            )
            .route(
                "/account/security/identities/{id}/delete",
                post(federation::unlink),
            )
            .route(
                "/account/link/{slug}",
                get(federation::link).post(federation::confirm_link),
            )
            .route("/account/security/authenticator", post(authenticator_setup))
            .route("/account/security/password", post(password_set))
            .route("/account/security/recovery-codes", post(recovery_codes))
            .route(
                "/account/security/recovery-codes/offer",
                get(recovery_offer),
            )
            .route(
                "/oauth/authorize",
                get(authorize::authorize).post(authorize::decide),
            )
            .route("/static/stube.css", get(stylesheet))
            .route("/static/fonts/{file}", get(font))
            .route("/static/webauthn.js", get(script))
            .route("/static/codes.js", get(codes_script))
            .route("/static/device-setup.js", get(device_setup::script))
            .fallback(page_not_found)
            .method_not_allowed_fallback(method_not_allowed)
            .layer(middleware::from_fn_with_state(self.clone(), session_gate))
            .layer(middleware::from_fn(resume::forget_with_the_session))
            .layer(middleware::from_fn_with_state(self.clone(), origin_check))
            .layer(middleware::from_fn_with_state(
                self.clone(),
                security_headers,
            ))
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

    /// The language of the signed-in account. A page never fails for it: without a session,
    /// or when it cannot be read (logged), the browser's language counts.
    async fn language(&self, headers: &HeaderMap) -> Language {
        let Some(cookie) = session_cookie(headers) else {
            return Language::Device;
        };
        self.0
            .sessions
            .language(&cookie)
            .await
            .unwrap_or_else(|error| {
                tracing::warn!(%error, "could not read the language of an account");
                Language::Device
            })
    }

    /// The client IP of `request` (design.md §7). `None` (logged) when the
    /// listener did not record the TCP peer: without it every client would
    /// share one throttle bucket, so the request must be refused.
    fn request_ip(&self, request: &Request) -> Option<IpAddr> {
        self.0
            .config
            .client_ip
            .resolve(request.extensions(), request.headers())
    }

    /// Starts a session after a successful sign-in and returns its
    /// `Set-Cookie` value.
    async fn start_session(
        &self,
        account: stube_sdk::AccountId,
        amr: Vec<Amr>,
        restricted: bool,
        auth_time: time::OffsetDateTime,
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
                auth_time,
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
            .start_session(account, amr, restricted, self.0.clock.now(), ip, headers)
            .await
        {
            Some(cookie) => ([(header::SET_COOKIE, cookie)], Redirect::to(to)).into_response(),
            None => unavailable(),
        }
    }

    /// [`Self::signed_in`] with a full session for somebody an upstream
    /// provider authenticated at `auth_time`.
    async fn signed_in_upstream(
        &self,
        account: stube_sdk::AccountId,
        auth_time: time::OffsetDateTime,
        ip: IpAddr,
        headers: &HeaderMap,
        to: &str,
    ) -> Response {
        match self
            .start_session(account, vec![Amr::Fed], false, auth_time, ip, headers)
            .await
        {
            Some(cookie) => ([(header::SET_COOKIE, cookie)], Redirect::to(to)).into_response(),
            None => unavailable(),
        }
    }
}

/// The value of the session cookie in `headers`, if any.
fn session_cookie(headers: &HeaderMap) -> Option<String> {
    cookie(headers, SESSION_COOKIE)
}

/// The value of the cookie `wanted` in `headers`, if any.
fn cookie(headers: &HeaderMap, wanted: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|pair| {
            let (name, value) = pair.trim().split_once('=')?;
            (name == wanted).then(|| value.to_owned())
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

/// A page that says one thing, not translated yet.
fn message(status: StatusCode, title: &str, detail: &str) -> Response {
    message_in(&texts::EN, status, (title, detail))
}

/// A page that says one thing in the language of `t`.
fn message_in(t: &Texts, status: StatusCode, message: (&str, &str)) -> Response {
    message_page(t, status, message, None)
}

/// A page that says one thing in the language of `t`, with one link to `href`.
fn message_with_link_in(
    t: &Texts,
    status: StatusCode,
    (title, detail): (&str, &str),
    (label, href): (&'static str, String),
) -> Response {
    message_page(t, status, (title, detail), Some(PageLink { label, href }))
}

fn message_page(
    t: &Texts,
    status: StatusCode,
    (title, detail): (&str, &str),
    link: Option<PageLink>,
) -> Response {
    render(
        &MessagePage {
            lang: t.lang,
            title: title.into(),
            detail: detail.into(),
            link,
        },
        status,
    )
}

fn unavailable() -> Response {
    let t = texts::current();
    message_in(t, StatusCode::SERVICE_UNAVAILABLE, t.common.unavailable)
}

/// The page shown while a bucket is full, with `Retry-After`.
fn rate_limited(limited: &crate::authn::throttle::RateLimited) -> Response {
    let t = texts::current();
    let mut response = message_in(t, StatusCode::TOO_MANY_REQUESTS, t.common.too_many_attempts);
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, limited.retry_after_header());
    response
}

/// Answers in the language of the account or the browser, and adds the security headers to
/// every response.
async fn security_headers(State(pages): State<Pages>, request: Request, next: Next) -> Response {
    let asked = request.headers().clone();
    let is_static = request.uri().path().starts_with("/static/");
    let choice = if is_static {
        Language::Device
    } else {
        pages.language(&asked).await
    };
    let mut response = texts::answer_in(choice, &asked, next.run(request)).await;
    secure(&mut response, is_static);
    response
}

/// The headers every page and its assets carry.
fn secure(response: &mut Response, is_static: bool) {
    let headers = response.headers_mut();
    if !is_static {
        headers.append(header::VARY, HeaderValue::from_static("accept-language"));
    }
    // A page may widen `form-action` for its own form (the authorization
    // page); every other response gets the default.
    headers
        .entry(header::CONTENT_SECURITY_POLICY)
        .or_insert(HeaderValue::from_static(CSP));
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
}

/// Shows a browser that asked for an address nothing answers a page, in place of the
/// problem document, which API, `WebDAV`, MCP and discovery clients keep.
pub async fn unknown_address(request: Request, next: Next) -> Response {
    let page_wanted = matches!(*request.method(), Method::GET | Method::HEAD)
        && !["/api/", "/dav/", "/mcp", "/.well-known/"]
            .iter()
            .any(|prefix| request.uri().path().starts_with(prefix))
        && request
            .headers()
            .get(header::ACCEPT)
            .and_then(|accept| accept.to_str().ok())
            .is_some_and(|accept| accept.contains("text/html"));
    if !page_wanted {
        return next.run(request).await;
    }
    let asked = request.headers().clone();
    let response = next.run(request).await;
    let problem = response
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|kind| kind.as_bytes() == stube_sdk::problem::PROBLEM_JSON.as_bytes());
    if response.status() != StatusCode::NOT_FOUND || !problem {
        return response;
    }
    let mut page = texts::answer_in(Language::Device, &asked, page_not_found()).await;
    secure(&mut page, false);
    page.headers_mut()
        .append(header::VARY, HeaderValue::from_static("accept-language"));
    page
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
        let t = texts::current();
        message_in(
            t,
            StatusCode::FORBIDDEN,
            (t.common.refused, t.common.foreign_form),
        )
    }
}

/// Sends a restricted session to `/account/security` from every other page.
async fn session_gate(State(pages): State<Pages>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let allowed = path == "/account/security"
        || path.starts_with("/account/security/")
        || path == "/logout"
        // Its token is its whole authority; a session changes nothing there.
        || path == "/device-setup"
        || path.starts_with("/device-setup/")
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
    t: &'static Texts,
    message: Option<String>,
    passkeys: bool,
    providers: Vec<federation::ProviderLink>,
    next: String,
    recovery_link: String,
}

#[derive(Template)]
#[template(path = "login_password.html")]
struct PasswordPage {
    t: &'static Texts,
    passkeys_available: bool,
    message: Option<String>,
    username: String,
    next: String,
    login_link: String,
}

#[derive(Template)]
#[template(path = "login_recovery.html")]
struct RecoveryPage {
    t: &'static Texts,
    message: Option<String>,
    login_link: String,
    next: String,
}

/// The authenticator key a restricted session asked for, and its sealed copy
/// that comes back with the password form.
struct KeyOffer {
    secret: String,
    uri: String,
    /// `uri` as a QR code, drawn here so the key goes nowhere else.
    qr: String,
    enrolment: String,
}

struct PasskeyRow {
    id: String,
    name: String,
    possibly_cloned: bool,
    created: String,
    last_used: String,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag switches one part of the template"
)]
#[derive(Template)]
#[template(path = "account_security.html")]
struct AccountSecurityPage {
    passkeys_available: bool,
    restricted: bool,
    /// Restricted because the account has no sign-in method yet, not because of a recovery.
    new_account: bool,
    message: Option<String>,
    passkeys: Vec<PasskeyRow>,
    no_recovery_codes: bool,
    has_password: bool,
    linked: Vec<federation::LinkedRow>,
    linkable: Vec<federation::ProviderLink>,
    csrf_identity_delete: String,
    authenticator: Option<KeyOffer>,
    csrf_authenticator: String,
    csrf_logout: String,
    csrf_passkey_register: String,
    csrf_passkey_delete: String,
    csrf_password: String,
    csrf_recovery_codes: String,
}

#[derive(Template)]
#[template(path = "recovery_codes.html")]
struct RecoveryCodesPage {
    t: &'static Texts,
    codes: Vec<String>,
    download: String,
    next: String,
    /// Whether this set replaced codes that still worked.
    replaced: bool,
}

/// A link at the end of a page that says one thing.
struct PageLink {
    label: &'static str,
    href: String,
}

#[derive(Template)]
#[template(path = "message.html")]
struct MessagePage {
    lang: &'static str,
    title: String,
    detail: String,
    /// The link below the text, where the page offers one.
    link: Option<PageLink>,
}

#[derive(Deserialize)]
struct NextQuery {
    #[serde(default)]
    next: String,
}

/// Where a sign-in continues: the resumed authorization request in `next`,
/// or the start page.
fn next_or_home(next: &str) -> &str {
    authorize::valid_next(next).unwrap_or("/")
}

/// The `next` of a page's query; a malformed query shows the page without
/// one.
fn query_next(query: Result<Query<NextQuery>, QueryRejection>) -> String {
    query
        .ok()
        .and_then(|Query(query)| authorize::valid_next(&query.next).map(str::to_owned))
        .unwrap_or_default()
}

/// The link back to `/login`, keeping `next`.
fn login_link(next: &str) -> String {
    if next.is_empty() {
        return "/login".into();
    }
    let query: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("next", next)
        .finish();
    format!("/login?{query}")
}

/// The link to `/login/recovery`, keeping `next`.
fn recovery_link(next: &str) -> String {
    login_link(next).replacen("/login", "/login/recovery", 1)
}

async fn login_page(
    State(pages): State<Pages>,
    query: Result<Query<NextQuery>, QueryRejection>,
) -> Response {
    login_page_with(&pages, None, query_next(query), StatusCode::OK).await
}

/// `/login` returning to `next`, with a message, if any.
async fn login_page_with(
    pages: &Pages,
    message: Option<&str>,
    next: String,
    status: StatusCode,
) -> Response {
    render(
        &LoginPage {
            t: texts::current(),
            message: message.map(str::to_owned),
            passkeys: pages.0.passkeys.available(),
            providers: federation::provider_links(pages, &next).await,
            recovery_link: recovery_link(&next),
            next,
        },
        status,
    )
}

#[derive(Deserialize, Default)]
struct UsernameQuery {
    #[serde(default)]
    username: String,
    #[serde(default)]
    next: String,
}

async fn password_page(
    State(pages): State<Pages>,
    query: Result<Query<UsernameQuery>, QueryRejection>,
) -> Response {
    let query = query.map(|Query(query)| query).unwrap_or_default();
    let next = authorize::valid_next(&query.next)
        .unwrap_or_default()
        .to_owned();
    render(
        &PasswordPage {
            t: texts::current(),
            passkeys_available: pages.0.passkeys.available(),
            message: None,
            username: query.username.chars().take(256).collect(),
            login_link: login_link(&next),
            next,
        },
        StatusCode::OK,
    )
}

async fn recovery_page(query: Result<Query<NextQuery>, QueryRejection>) -> Response {
    recovery_page_with(None, query_next(query), StatusCode::OK)
}

fn recovery_page_with(message: Option<&str>, next: String, status: StatusCode) -> Response {
    render(
        &RecoveryPage {
            t: texts::current(),
            message: message.map(str::to_owned),
            login_link: login_link(&next),
            next,
        },
        status,
    )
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
    asset("text/css; charset=utf-8", &STYLESHEET)
}

#[derive(Deserialize)]
struct FontPath {
    file: String,
}

async fn font(Path(path): Path<FontPath>) -> Response {
    match FONTS.iter().find(|(name, _)| *name == path.file) {
        Some((_, bytes)) => (
            [
                (header::CONTENT_TYPE, "font/woff2"),
                (header::CACHE_CONTROL, "public, max-age=3600"),
            ],
            *bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// `text` as a QR code to put into a page: dark on light with its quiet zone,
/// whatever the page's colours are.
fn qr_svg(text: &str) -> Option<String> {
    let svg = QrCode::new(text)
        .ok()?
        .render::<qrcode::render::svg::Color<'_>>()
        .build();
    // Inside a page the XML declaration has no place.
    svg.find("<svg").map(|start| svg[start..].to_owned())
}

async fn codes_script() -> Response {
    asset("text/javascript; charset=utf-8", CODES_JS)
}

async fn script() -> Response {
    asset("text/javascript; charset=utf-8", WEBAUTHN_JS)
}

#[derive(Deserialize)]
struct PasswordForm {
    username: String,
    password: String,
    code: String,
    #[serde(default)]
    next: String,
}

async fn password_sign_in(State(pages): State<Pages>, request: Request) -> Response {
    let Some(ip) = pages.request_ip(&request) else {
        return unavailable();
    };
    let headers = request.headers().clone();
    let Ok(Form(form)) = Form::<PasswordForm>::from_request(request, &()).await else {
        return render(
            &PasswordPage {
                t: texts::current(),
                passkeys_available: pages.0.passkeys.available(),
                message: Some(texts::current().sign_in.failed.into()),
                username: String::new(),
                next: String::new(),
                login_link: login_link(""),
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
                .signed_in(
                    account,
                    vec![Amr::Pwd, Amr::Otp],
                    false,
                    ip,
                    &headers,
                    next_or_home(&form.next),
                )
                .await
        }
        Err(LoginError::Failed) => render(
            &PasswordPage {
                t: texts::current(),
                passkeys_available: pages.0.passkeys.available(),
                message: Some(texts::current().sign_in.failed.into()),
                username: String::new(),
                next: authorize::valid_next(&form.next)
                    .unwrap_or_default()
                    .to_owned(),
                login_link: login_link(authorize::valid_next(&form.next).unwrap_or_default()),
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
    #[serde(default)]
    next: String,
}

async fn recovery_sign_in(State(pages): State<Pages>, request: Request) -> Response {
    let Some(ip) = pages.request_ip(&request) else {
        return unavailable();
    };
    let headers = request.headers().clone();
    let Ok(Form(form)) = Form::<RecoveryForm>::from_request(request, &()).await else {
        return recovery_page_with(
            Some(texts::current().sign_in.failed),
            String::new(),
            StatusCode::BAD_REQUEST,
        );
    };
    let next = authorize::valid_next(&form.next).unwrap_or_default();
    match pages.0.login.recovery(&form.username, &form.code, ip).await {
        Ok(account) => {
            let mut response = pages
                .signed_in(
                    account,
                    vec![Amr::Rec],
                    true,
                    ip,
                    &headers,
                    "/account/security",
                )
                .await;
            if let Some(cookie) = resume::remember(pages.0.authorizer.as_ref(), next) {
                response.headers_mut().append(header::SET_COOKIE, cookie);
            }
            response
        }
        Err(LoginError::Failed) => recovery_page_with(
            Some(texts::current().sign_in.failed),
            next.to_owned(),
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
    let (title, detail) = texts::current().common.too_many_attempts;
    let mut response = json_error(StatusCode::TOO_MANY_REQUESTS, &format!("{title}. {detail}"));
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, limited.retry_after_header());
    response
}

fn json_registration_unavailable(error: &dyn std::fmt::Display) -> Response {
    tracing::error!(%error, "passkey registration failed");
    json_error(
        StatusCode::SERVICE_UNAVAILABLE,
        texts::current().passkey.unavailable,
    )
}

fn json_unavailable(error: &dyn std::fmt::Display) -> Response {
    tracing::error!(%error, "passkey sign-in failed");
    json_error(
        StatusCode::SERVICE_UNAVAILABLE,
        texts::current().sign_in.passkey_unavailable,
    )
}

/// The answer of passkey endpoints when `public_url` cannot be a relying
/// party: expected, so neither counted nor logged.
fn passkeys_off() -> Response {
    json_error(StatusCode::NOT_FOUND, texts::current().sign_in.passkey_off)
}

async fn passkey_start(State(pages): State<Pages>, request: Request) -> Response {
    if !pages.0.passkeys.available() {
        return passkeys_off();
    }
    let Some(ip) = pages.request_ip(&request) else {
        return json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            texts::current().sign_in.passkey_unavailable,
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
    #[serde(default)]
    next: Option<String>,
}

async fn passkey_finish(State(pages): State<Pages>, request: Request) -> Response {
    let Some(ip) = pages.request_ip(&request) else {
        return json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            texts::current().sign_in.passkey_unavailable,
        );
    };
    let headers = request.headers().clone();
    let Ok(Json(finish)) = Json::<PasskeyFinish>::from_request(request, &()).await else {
        return json_error(
            StatusCode::BAD_REQUEST,
            texts::current().sign_in.passkey_failed,
        );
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
        Err(PasskeyError::LoginFailed) => {
            return json_error(
                StatusCode::UNAUTHORIZED,
                texts::current().sign_in.passkey_failed,
            );
        }
        Err(error) => return json_unavailable(&error),
    };
    pages.0.login.passkey_succeeded(attempt).await;
    match pages
        .start_session(
            account,
            vec![Amr::Hwk],
            false,
            pages.0.clock.now(),
            ip,
            &headers,
        )
        .await
    {
        Some(cookie) => (
            [(header::SET_COOKIE, cookie)],
            Json(json!({ "redirect": next_or_home(finish.next.as_deref().unwrap_or_default()) })),
        )
            .into_response(),
        None => json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            texts::current().sign_in.passkey_unavailable,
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
    end_session(&pages, &headers, "/login").await
}

/// Ends the browser session the request's cookie names, drops the cookie and goes to `location`.
async fn end_session(pages: &Pages, headers: &HeaderMap, location: &str) -> Response {
    if let Some(cookie) = session_cookie(headers)
        && let Err(error) = pages.0.sessions.end(&cookie).await
    {
        tracing::error!(%error, "could not end a browser session");
        return unavailable();
    }
    (
        [(header::SET_COOKIE, Sessions::clear_cookie())],
        Redirect::to(location),
    )
        .into_response()
}

/// `Sealer` purpose of an enrolment form's TOTP secret; the context is the
/// session ID, so a sealed secret works only in the session it was shown to.
const ENROLMENT_SEAL_PURPOSE: &str = "identity/totp-enrolment/v1";
/// The enrolment form field: `secret` sealed to `session`, in base64url.
fn seal_enrolment(pages: &Pages, session: &Session, secret: &TotpSecret) -> Option<String> {
    let sealed = pages
        .0
        .sealer
        .seal(
            ENROLMENT_SEAL_PURPOSE,
            session.id.uuid().as_bytes(),
            secret.as_bytes(),
        )
        .ok()?;
    Some(base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        sealed,
    ))
}

/// The TOTP secret of an enrolment form field sealed to `session`.
fn open_enrolment(pages: &Pages, session: &Session, field: &str) -> Option<TotpSecret> {
    let sealed = base64::Engine::decode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        field.as_bytes(),
    )
    .ok()?;
    let bytes = zeroize::Zeroizing::new(
        pages
            .0
            .sealer
            .open(
                ENROLMENT_SEAL_PURPOSE,
                session.id.uuid().as_bytes(),
                &sealed,
            )
            .ok()?,
    );
    TotpSecret::from_bytes(&bytes)
}

/// How recent a full session's sign-in must be for changes.
const FRESH_AUTH: time::Duration = time::Duration::minutes(10);

/// What a change on `/account/security` does, for the session rules.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Change {
    /// Adds a credential; a restricted session may do this once.
    Enrol,
    /// Anything else; full sessions only.
    Other,
}

/// The live session of a page request, or the answer for none (sign in)
/// or an unreadable one (unavailable).
async fn require_session(pages: &Pages, headers: &HeaderMap) -> Result<Session, Response> {
    match pages.session(headers).await {
        Ok(Some(session)) => Ok(session),
        Ok(None) => Err(Redirect::to("/login").into_response()),
        Err(()) => Err(unavailable()),
    }
}

/// An ID under which a session keeps a request while its page is shown.
fn pending_id() -> Option<String> {
    let mut id = [0u8; 16];
    crate::crypto::fill_random(&mut id).ok()?;
    Some(base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        id,
    ))
}

/// How a refused change is answered: a page, or JSON for the scripts.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reply {
    Page,
    Json,
}

impl Reply {
    fn refuse(self, status: StatusCode, title: &str, detail: &str) -> Response {
        match self {
            Self::Page => message(status, title, detail),
            Self::Json => json_error(status, detail),
        }
    }

    /// Sends the person to sign in again.
    fn sign_in(self) -> Response {
        match self {
            Self::Page => Redirect::to("/login").into_response(),
            Self::Json => (
                StatusCode::UNAUTHORIZED,
                Json(json!({
                    "message": "Sign in again to make this change.",
                    "redirect": "/login",
                })),
            )
                .into_response(),
        }
    }
}

/// The session of a change request, or the answer refusing it: no session
/// or a sign-in older than 10 minutes (sign in again; this also ends a
/// forgotten recovery-code session's power to enrol), a bad CSRF token
/// (403), or a restricted session doing more than enrolling (403).
async fn change_session(
    pages: &Pages,
    headers: &HeaderMap,
    form: &str,
    presented_csrf: &str,
    change: Change,
    reply: Reply,
) -> Result<Session, Response> {
    let session = match pages.session(headers).await {
        Ok(Some(session)) => session,
        Ok(None) => return Err(reply.sign_in()),
        Err(()) => {
            return Err(reply.refuse(
                StatusCode::SERVICE_UNAVAILABLE,
                "Sign-in is unavailable",
                "Stube could not finish this right now. Try again in a moment.",
            ));
        }
    };
    if !csrf::verify(session.csrf_secret(), form, presented_csrf) {
        return Err(reply.refuse(
            StatusCode::FORBIDDEN,
            "Request refused",
            "This form has expired. Reload the page and try again.",
        ));
    }
    if session.restricted && change != Change::Enrol {
        return Err(reply.refuse(
            StatusCode::FORBIDDEN,
            "Add a sign-in method first",
            "After signing in with a recovery code, add a passkey or a password first.",
        ));
    }
    if pages.0.clock.now() - session.auth_time > FRESH_AUTH {
        return Err(reply.sign_in());
    }
    Ok(session)
}

/// After a restricted session enrolled a credential, makes it full; `false`
/// (logged) when that failed.
async fn upgrade_if_restricted(pages: &Pages, session: &Session, amr: &[Amr]) -> bool {
    if !session.restricted {
        return true;
    }
    match pages.0.sessions.upgrade(session.id, amr).await {
        Ok(()) => true,
        Err(error) => {
            tracing::error!(%error, "could not upgrade a restricted session");
            false
        }
    }
}

const SECURITY: &str = "/account/security";
const RECOVERY_OFFER: &str = "/account/security/recovery-codes/offer";
/// Stube itself, where somebody goes who has nothing left to set up.
const DESKTOP: &str = "/";

/// Where a person goes after adding a sign-in method. One who had to add it, and has no
/// recovery code left, is offered to save some first.
async fn after_enrolment(pages: &Pages, session: &Session, headers: &HeaderMap) -> String {
    if !session.restricted {
        return SECURITY.into();
    }
    match pages
        .0
        .login
        .recovery_codes()
        .has_unused(session.account)
        .await
    {
        Ok(false) => RECOVERY_OFFER.into(),
        Ok(true) => resume::recall(headers).unwrap_or_else(|| SECURITY.into()),
        Err(error) => {
            tracing::error!(%error, "could not read the recovery codes");
            SECURITY.into()
        }
    }
}

#[derive(Template)]
#[template(path = "recovery_offer.html")]
struct RecoveryOfferPage {
    t: &'static Texts,
    csrf: String,
    next: String,
}

/// `GET`: offers recovery codes to somebody who has none, and creates nothing.
async fn recovery_offer(State(pages): State<Pages>, headers: HeaderMap) -> Response {
    let session = match require_session(&pages, &headers).await {
        Ok(session) => session,
        Err(refused) => return refused,
    };
    let next = resume::recall(&headers).unwrap_or_else(|| DESKTOP.into());
    if session.restricted {
        return Redirect::to(SECURITY).into_response();
    }
    match pages
        .0
        .login
        .recovery_codes()
        .has_unused(session.account)
        .await
    {
        Ok(false) => render(
            &RecoveryOfferPage {
                t: texts::current(),
                csrf: csrf::token(session.csrf_secret(), "recovery-codes"),
                next,
            },
            StatusCode::OK,
        ),
        Ok(true) => Redirect::to(&next).into_response(),
        Err(error) => {
            tracing::error!(%error, "could not read the recovery codes");
            unavailable()
        }
    }
}

/// The note when a credential was added but the session stayed restricted.
const ADDED_SIGN_IN_AGAIN: &str = "Your new sign-in method was saved. Sign in with it to continue.";

fn format_time(time: time::OffsetDateTime) -> String {
    let format = time::macros::format_description!("[year]-[month]-[day] [hour]:[minute] UTC");
    time.format(format).unwrap_or_default()
}

async fn account_security(State(pages): State<Pages>, headers: HeaderMap) -> Response {
    let session = match require_session(&pages, &headers).await {
        Ok(session) => session,
        Err(refused) => return refused,
    };
    security_page(&pages, &session, None, Key::Withheld, StatusCode::OK).await
}

#[derive(Deserialize)]
struct AuthenticatorForm {
    #[serde(default)]
    csrf: String,
}

/// "Set up authenticator app". A key is shown only here and when a password form
/// is refused.
async fn authenticator_setup(
    State(pages): State<Pages>,
    headers: HeaderMap,
    Form(form): Form<AuthenticatorForm>,
) -> Response {
    let session = match change_session(
        &pages,
        &headers,
        "authenticator",
        &form.csrf,
        Change::Enrol,
        Reply::Page,
    )
    .await
    {
        Ok(session) => session,
        Err(refused) => return refused,
    };
    security_page(&pages, &session, None, Key::Asked, StatusCode::OK).await
}

/// Whether the person asked to set up an authenticator app.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Asked,
    Withheld,
}

/// Renders `/account/security` for `session`. Only a restricted session that
/// asked gets an authenticator key; a full session sets its password up in
/// Settings.
async fn security_page(
    pages: &Pages,
    session: &Session,
    note: Option<&str>,
    key: Key,
    status: StatusCode,
) -> Response {
    let account = match pages.0.accounts.get(session.account).await {
        Ok(Some(account)) => account,
        Ok(None) => return Redirect::to("/login").into_response(),
        Err(error) => {
            tracing::error!(%error, "could not read the account");
            return unavailable();
        }
    };
    let passkeys = match pages.0.passkeys.list(session.account).await {
        Ok(passkeys) => passkeys,
        Err(error) => {
            tracing::error!(%error, "could not list passkeys");
            return unavailable();
        }
    };
    let has_password = match pages
        .0
        .login
        .passwords()
        .has_password(session.account)
        .await
    {
        Ok(has) => has,
        Err(error) => {
            tracing::error!(%error, "could not read the password credential");
            return unavailable();
        }
    };
    let no_recovery_codes = match pages
        .0
        .login
        .recovery_codes()
        .has_unused(session.account)
        .await
    {
        Ok(unused) => !unused && !session.restricted,
        Err(error) => {
            tracing::error!(%error, "could not read the recovery codes");
            return unavailable();
        }
    };
    let Some((linked, linkable)) = federation::linked_section(pages, session.account).await else {
        return unavailable();
    };
    let authenticator = if session.restricted && key == Key::Asked {
        let Ok(secret) = TotpSecret::generate() else {
            return unavailable();
        };
        let Some(enrolment) = seal_enrolment(pages, session, &secret) else {
            return unavailable();
        };
        let uri = secret.provisioning_uri(&account.username);
        let Some(qr) = qr_svg(&uri) else {
            return unavailable();
        };
        Some(KeyOffer {
            secret: secret.to_base32(),
            uri,
            qr,
            enrolment,
        })
    } else {
        None
    };
    let secret_csrf = |form| csrf::token(session.csrf_secret(), form);
    render(
        &AccountSecurityPage {
            passkeys_available: pages.0.passkeys.available(),
            restricted: session.restricted,
            new_account: session.restricted && session.amr.is_empty(),
            message: note.map(str::to_owned),
            passkeys: passkeys
                .into_iter()
                .map(|p| PasskeyRow {
                    id: p.id.uuid().to_string(),
                    name: p.name,
                    possibly_cloned: p.possibly_cloned,
                    created: format_time(p.created_at),
                    last_used: p.last_used_at.map_or_else(|| "never".into(), format_time),
                })
                .collect(),
            has_password,
            no_recovery_codes,
            linked,
            linkable,
            csrf_identity_delete: secret_csrf(federation::UNLINK_FORM),
            authenticator,
            csrf_authenticator: secret_csrf("authenticator"),
            csrf_logout: secret_csrf("logout"),
            csrf_passkey_register: secret_csrf("passkey-register"),
            csrf_passkey_delete: secret_csrf("passkey-delete"),
            csrf_password: secret_csrf("password"),
            csrf_recovery_codes: secret_csrf("recovery-codes"),
        },
        status,
    )
}

#[derive(Deserialize)]
struct CsrfJson {
    #[serde(default)]
    csrf: String,
}

async fn passkey_register_start(
    State(pages): State<Pages>,
    headers: HeaderMap,
    Json(body): Json<CsrfJson>,
) -> Response {
    if !pages.0.passkeys.available() {
        return passkeys_off();
    }
    let session = match change_session(
        &pages,
        &headers,
        "passkey-register",
        &body.csrf,
        Change::Enrol,
        Reply::Json,
    )
    .await
    {
        Ok(session) => session,
        Err(refused) => return refused,
    };
    match pages.0.passkeys.start_registration(session.account).await {
        Ok((ceremony, options)) => {
            Json(json!({ "ceremony": ceremony.uuid(), "options": options })).into_response()
        }
        Err(error) => json_registration_unavailable(&error),
    }
}

#[derive(Deserialize)]
struct PasskeyRegisterFinish {
    #[serde(default)]
    csrf: String,
    ceremony: Uuid,
    name: String,
    credential: RegisterPublicKeyCredential,
}

async fn passkey_register_finish(
    State(pages): State<Pages>,
    headers: HeaderMap,
    Json(body): Json<PasskeyRegisterFinish>,
) -> Response {
    let session = match change_session(
        &pages,
        &headers,
        "passkey-register",
        &body.csrf,
        Change::Enrol,
        Reply::Json,
    )
    .await
    {
        Ok(session) => session,
        Err(refused) => return refused,
    };
    match pages
        .0
        .passkeys
        .finish_registration(
            session.account,
            CeremonyId::from_uuid(body.ceremony),
            &body.name,
            &body.credential,
        )
        .await
    {
        Ok(_) => {
            if upgrade_if_restricted(&pages, &session, &[Amr::Hwk]).await {
                let next = after_enrolment(&pages, &session, &headers).await;
                Json(json!({ "redirect": next })).into_response()
            } else {
                json_error(StatusCode::SERVICE_UNAVAILABLE, ADDED_SIGN_IN_AGAIN)
            }
        }
        Err(PasskeyError::InvalidName) => json_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Give the passkey a name of up to 100 characters.",
        ),
        Err(
            PasskeyError::CeremonyInvalid
            | PasskeyError::RegistrationFailed(_)
            | PasskeyError::AlreadyRegistered,
        ) => json_error(
            StatusCode::UNPROCESSABLE_ENTITY,
            "That passkey could not be added. Try again.",
        ),
        Err(error) => json_registration_unavailable(&error),
    }
}

/// The `{id}` of a passkey route, by name: when the binary mounts the pages
/// under a wildcard, its capture arrives too and is ignored.
#[derive(Deserialize)]
struct PasskeyPath {
    id: Uuid,
}

async fn passkey_delete(
    State(pages): State<Pages>,
    Path(PasskeyPath { id }): Path<PasskeyPath>,
    headers: HeaderMap,
    Form(form): Form<CsrfForm>,
) -> Response {
    let session = match change_session(
        &pages,
        &headers,
        "passkey-delete",
        &form.csrf,
        Change::Other,
        Reply::Page,
    )
    .await
    {
        Ok(session) => session,
        Err(refused) => return refused,
    };
    match pages
        .0
        .passkeys
        .delete(session.account, PasskeyId::from_uuid(id))
        .await
    {
        Ok(()) => Redirect::to("/account/security").into_response(),
        Err(PasskeyError::NotFound) => message(
            StatusCode::NOT_FOUND,
            "Passkey not found",
            "That passkey does not exist or was already removed.",
        ),
        Err(PasskeyError::LastCredential) => {
            security_page(
                &pages,
                &session,
                Some("This is your only way to sign in. Add another passkey or a password first."),
                Key::Withheld,
                StatusCode::CONFLICT,
            )
            .await
        }
        Err(error) => {
            tracing::error!(%error, "could not delete a passkey");
            unavailable()
        }
    }
}

#[derive(Deserialize)]
struct PasswordSetForm {
    #[serde(default)]
    csrf: String,
    enrolment: String,
    password: String,
    code: String,
}

async fn password_set(
    State(pages): State<Pages>,
    headers: HeaderMap,
    Form(form): Form<PasswordSetForm>,
) -> Response {
    let session = match change_session(
        &pages,
        &headers,
        "password",
        &form.csrf,
        Change::Enrol,
        Reply::Page,
    )
    .await
    {
        Ok(session) => session,
        Err(refused) => return refused,
    };
    let secret = open_enrolment(&pages, &session, &form.enrolment);
    let Some(secret) = secret else {
        return security_page(
            &pages,
            &session,
            Some("This form has expired. Scan the new code and try again."),
            Key::Asked,
            StatusCode::UNPROCESSABLE_ENTITY,
        )
        .await;
    };
    let note = match pages
        .0
        .login
        .passwords()
        .set(session.account, &form.password, &secret, &form.code)
        .await
    {
        Ok(()) => {
            if upgrade_if_restricted(&pages, &session, &[Amr::Pwd, Amr::Otp]).await {
                let next = after_enrolment(&pages, &session, &headers).await;
                return Redirect::to(&next).into_response();
            }
            return message(
                StatusCode::SERVICE_UNAVAILABLE,
                "Saved",
                ADDED_SIGN_IN_AGAIN,
            );
        }
        Err(PasswordError::TooShort) => "Use at least 12 characters.",
        Err(PasswordError::TooLong) => "Use at most 128 characters.",
        Err(PasswordError::InvalidTotpCode) => {
            "That code does not match. Scan the new code and enter the number it shows."
        }
        Err(error) => {
            tracing::error!(%error, "could not set a password");
            return unavailable();
        }
    };
    security_page(
        &pages,
        &session,
        Some(note),
        Key::Asked,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await
}

#[derive(Deserialize)]
struct RecoveryCodesForm {
    #[serde(default)]
    csrf: String,
    /// Whether the offer after a first sign-in method sent it, not the security page.
    #[serde(default)]
    offered: bool,
}

async fn recovery_codes(
    State(pages): State<Pages>,
    headers: HeaderMap,
    Form(form): Form<RecoveryCodesForm>,
) -> Response {
    let session = match change_session(
        &pages,
        &headers,
        "recovery-codes",
        &form.csrf,
        Change::Other,
        Reply::Page,
    )
    .await
    {
        Ok(session) => session,
        Err(refused) => return refused,
    };
    let recovery = pages.0.login.recovery_codes();
    let replaced = match recovery.has_unused(session.account).await {
        Ok(unused) => unused,
        Err(error) => {
            tracing::error!(%error, "could not look for recovery codes");
            return unavailable();
        }
    };
    match recovery.regenerate(session.account).await {
        Ok(codes) => {
            let codes: Vec<String> = codes
                .iter()
                .map(|c| crate::authn::recovery::display(c))
                .collect();
            // Codes hold only letters, digits and hyphens.
            let download = format!("data:text/plain;charset=utf-8,{}", codes.join("%0A"));
            let after = if form.offered { DESKTOP } else { SECURITY };
            let next = resume::recall(&headers).unwrap_or_else(|| after.into());
            let page = RecoveryCodesPage {
                t: texts::current(),
                codes,
                download,
                next,
                replaced,
            };
            let mut response = render(&page, StatusCode::OK);
            response
                .headers_mut()
                .append(header::SET_COOKIE, resume::forget());
            response
        }
        Err(error) => {
            tracing::error!(%error, "could not generate recovery codes");
            unavailable()
        }
    }
}

#[derive(Template)]
#[template(path = "setup.html")]
struct SetupPage {
    passkeys_available: bool,
    token: String,
    resume: bool,
    message: Option<String>,
    username: String,
    display_name: String,
    household: String,
}

fn setup_not_found() -> Response {
    message(
        StatusCode::NOT_FOUND,
        "This page doesn’t exist.",
        "This setup link is not valid. Use the link from the server log or the setup-token file.",
    )
}

#[derive(Deserialize)]
struct SetupQuery {
    #[serde(default)]
    token: String,
}

/// `GET /setup?token=`: the setup form for the current token; 404 (counted
/// per IP) for any other token or once setup is done.
async fn setup_page(State(pages): State<Pages>, request: Request) -> Response {
    let Some(ip) = pages.request_ip(&request) else {
        return unavailable();
    };
    let attempt = match pages.0.login.setup_attempt(ip).await {
        Ok(attempt) => attempt,
        Err(LoginError::RateLimited(limited)) => return rate_limited(&limited),
        Err(error) => {
            tracing::error!(%error, "setup attempt could not be counted");
            return unavailable();
        }
    };
    let token = Query::<SetupQuery>::try_from_uri(request.uri())
        .map(|Query(query)| query.token)
        .unwrap_or_default();
    match pages.0.bootstrap.check(&token).await {
        Ok(true) => {
            pages.0.login.release(attempt).await;
            let resume = match pages.0.bootstrap.pending_admin().await {
                Ok(admin) => admin.is_some(),
                Err(error) => {
                    tracing::error!(%error, "could not read the setup state");
                    return unavailable();
                }
            };
            render(
                &SetupPage {
                    passkeys_available: pages.0.passkeys.available(),
                    token,
                    resume,
                    message: None,
                    username: String::new(),
                    display_name: String::new(),
                    household: String::new(),
                },
                StatusCode::OK,
            )
        }
        Ok(false) => setup_not_found(),
        Err(error) => {
            tracing::error!(%error, "could not check the setup token");
            unavailable()
        }
    }
}

#[derive(Template)]
#[template(path = "recover.html")]
struct RecoverPage {
    t: &'static Texts,
}

fn link_gone() -> Response {
    let t = texts::current();
    message_in(t, StatusCode::NOT_FOUND, t.sign_in.link_gone)
}

/// `GET /recover/{token}`: changes nothing, so a link preview does not use the link up.
async fn recover_page(State(pages): State<Pages>, Path(token): Path<RecoverPath>) -> Response {
    let now = pages.0.clock.now();
    match pages
        .0
        .bootstrap
        .check_recovery_link(&token.token, now)
        .await
    {
        Ok(true) => render(
            &RecoverPage {
                t: texts::current(),
            },
            StatusCode::OK,
        ),
        Ok(false) => link_gone(),
        Err(error) => {
            tracing::error!(%error, "could not check a recovery link");
            unavailable()
        }
    }
}

/// `POST /recover/{token}`: a restricted session that continues on `/account/security`.
async fn recover(
    State(pages): State<Pages>,
    Path(token): Path<RecoverPath>,
    request: Request,
) -> Response {
    let Some(ip) = pages.request_ip(&request) else {
        return unavailable();
    };
    let now = pages.0.clock.now();
    match pages.0.bootstrap.use_recovery_link(&token.token, now).await {
        Ok(Some(account)) => {
            tracing::warn!(account = %account.uuid(), "a recovery link was used");
            pages
                .signed_in(
                    account,
                    vec![Amr::Rec],
                    true,
                    ip,
                    request.headers(),
                    "/account/security",
                )
                .await
        }
        Ok(None) => link_gone(),
        Err(error) => {
            tracing::error!(%error, "could not use a recovery link");
            unavailable()
        }
    }
}

#[derive(Deserialize)]
struct RecoverPath {
    token: String,
}

#[derive(Deserialize)]
struct SetupForm {
    #[serde(default)]
    token: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    household: String,
}

/// `POST /setup`: creates the first admin and household and starts a
/// restricted session that continues on `/account/security`.
async fn setup_submit(State(pages): State<Pages>, request: Request) -> Response {
    let Some(ip) = pages.request_ip(&request) else {
        return unavailable();
    };
    let headers = request.headers().clone();
    let attempt = match pages.0.login.setup_attempt(ip).await {
        Ok(attempt) => attempt,
        Err(LoginError::RateLimited(limited)) => return rate_limited(&limited),
        Err(error) => {
            tracing::error!(%error, "setup attempt could not be counted");
            return unavailable();
        }
    };
    let Ok(Form(form)) = Form::<SetupForm>::from_request(request, &()).await else {
        return setup_not_found();
    };
    let first = FirstAdmin::new(&form.username, &form.display_name, &form.household);
    let retry = |note: &str| {
        render(
            &SetupPage {
                passkeys_available: pages.0.passkeys.available(),
                token: form.token.clone(),
                resume: false,
                message: Some(note.into()),
                username: form.username.clone(),
                display_name: form.display_name.clone(),
                household: form.household.clone(),
            },
            StatusCode::UNPROCESSABLE_ENTITY,
        )
    };
    match pages.0.bootstrap.complete(&form.token, &first).await {
        Ok(account) => {
            pages.0.login.release(attempt).await;
            pages
                .signed_in(account, Vec::new(), true, ip, &headers, "/account/security")
                .await
        }
        Err(BootstrapError::Unavailable) => setup_not_found(),
        // Only the holder of the real token learns that it was used.
        Err(BootstrapError::AlreadyUsed) => message(
            StatusCode::CONFLICT,
            "Setup is already done",
            "This Stube is set up. Sign in instead.",
        ),
        Err(BootstrapError::Account(error)) => {
            pages.0.login.release(attempt).await;
            retry(match error {
                AccountError::InvalidUsername => {
                    "Use 1 to 64 characters from a-z, 0-9, dot, underscore and hyphen for the username."
                }
                AccountError::InvalidDisplayName => "Enter your name (up to 200 characters).",
                AccountError::Household(_) => "Enter a household name (up to 200 characters).",
                _ => "That did not work. Check the fields and try again.",
            })
        }
        Err(error) => {
            tracing::error!(%error, "setup failed");
            unavailable()
        }
    }
}

async fn page_not_found() -> Response {
    let t = texts::current();
    let (title, detail) = t.common.not_found;
    message_with_link_in(
        t,
        StatusCode::NOT_FOUND,
        (title, detail),
        (t.common.open_stube, "/".to_owned()),
    )
}

async fn method_not_allowed() -> Response {
    let t = texts::current();
    message_in(t, StatusCode::METHOD_NOT_ALLOWED, t.common.not_allowed)
}
