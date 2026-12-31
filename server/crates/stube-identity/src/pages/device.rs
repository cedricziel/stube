//! `/device`: a person answers a device that signs in with a code (RFC 8628 §3.3).
//!
//! Anybody can start a request and send its link, so opening the link only fills in the
//! code. The person presses once to look it up and once more to answer, both times beside
//! the code to compare. No MCP tool allows a device: an agent cannot see which one the
//! person has in front of them, and allowing it is the person's decision.
//! `ParityExemption` names a tool without a route, so it cannot record this.

use std::net::IpAddr;

use askama::Template;
use axum::Form;
use axum::extract::{FromRequest, Query, Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;

use super::authorize::HouseholdChoice;
use super::texts::{self, Texts};
use super::{Pages, csrf, message_in, page_not_found, rate_limited, render, unavailable};
use crate::authn::session::Session;
use crate::authn::throttle::ThrottleError;
use crate::oauth::authorize::Authorizer;
use crate::oauth::token::device::{
    Approval, Decided, DeviceError, DeviceGrants, DeviceRequest, UserCode,
};

/// The CSRF form IDs of the two pages.
const ENTRY: &str = "device";
const DECISION: &str = "device-decision";

#[derive(Template)]
#[template(path = "device.html")]
struct EntryPage {
    t: &'static Texts,
    code: String,
    /// Whether `code` came with the link.
    prefilled: bool,
    wrong: bool,
    csrf: String,
}

#[derive(Template)]
#[template(path = "device_confirm.html")]
struct ConfirmPage {
    t: &'static Texts,
    code: String,
    client_name: String,
    display_name: String,
    username: String,
    scopes: Vec<String>,
    households: Vec<HouseholdChoice>,
    csrf: String,
    request: String,
}

/// The page with `code` filled in, if there is one.
fn address(code: Option<&UserCode>) -> String {
    code.map_or_else(
        || "/device".to_owned(),
        |code| format!("/device?user_code={}", code.display()),
    )
}

/// Whether `next` is an address that [`address`] makes.
pub(super) fn valid_next(next: &str) -> bool {
    let code = next.strip_prefix("/device?user_code=");
    next == "/device"
        || code
            .and_then(UserCode::parse)
            .is_some_and(|code| address(Some(&code)) == next)
}

/// The sign-in page, returning here afterwards.
fn sign_in_location(code: Option<&UserCode>) -> String {
    let next: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("next", &address(code))
        .finish();
    format!("/login?{next}")
}

fn sign_in(code: Option<&UserCode>) -> Response {
    Redirect::to(&sign_in_location(code)).into_response()
}

fn failed(error: &dyn std::fmt::Display) -> Response {
    tracing::error!(%error, "a device request could not be answered");
    unavailable()
}

fn refused(error: DeviceError) -> Response {
    match error {
        DeviceError::Throttle(ThrottleError::Limited(limited)) => rate_limited(&limited),
        error => failed(&error),
    }
}

fn say(status: StatusCode, message: fn(&Texts) -> texts::Message) -> Response {
    let t = texts::current();
    message_in(t, status, message(t))
}

fn gone() -> Response {
    say(StatusCode::BAD_REQUEST, |t| t.device.gone)
}

fn entry_page(session: &Session, code: String, wrong: bool) -> Response {
    let status = if wrong {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::OK
    };
    let page = EntryPage {
        t: texts::current(),
        prefilled: !code.is_empty() && !wrong,
        code,
        wrong,
        csrf: csrf::token(session.csrf_secret(), ENTRY),
    };
    render(&page, status)
}

#[derive(Deserialize)]
struct Link {
    #[serde(default)]
    user_code: String,
}

/// `GET /device`. Looks nothing up, so a link alone neither changes nor tells anything.
pub(super) async fn page(State(pages): State<Pages>, request: Request) -> Response {
    if pages.0.devices.is_none() {
        return page_not_found().await;
    }
    let code = Query::<Link>::try_from_uri(request.uri())
        .ok()
        .and_then(|Query(link)| UserCode::parse(&link.user_code));
    match pages.session(request.headers()).await {
        Ok(Some(session)) => {
            let code = code.as_ref().map(UserCode::display).unwrap_or_default();
            entry_page(&session, code, false)
        }
        Ok(None) => sign_in(code.as_ref()),
        Err(()) => unavailable(),
    }
}

/// A posted form with its sender.
struct Posted<F> {
    devices: DeviceGrants,
    authorizer: Authorizer,
    ip: IpAddr,
    headers: HeaderMap,
    session: Session,
    form: F,
}

/// What both forms carry.
trait DeviceForm: DeserializeOwned {
    /// The CSRF form ID.
    const ID: &str;
    fn csrf(&self) -> &str;
    fn user_code(&self) -> &str;
}

/// Reads a form of this page from somebody signed in, or refuses it.
async fn posted<F: DeviceForm>(pages: &Pages, request: Request) -> Result<Posted<F>, Response> {
    let (Some(devices), Some(authorizer)) = (&pages.0.devices, &pages.0.authorizer) else {
        return Err(page_not_found().await);
    };
    let ip = pages.request_ip(&request).ok_or_else(unavailable)?;
    let headers = request.headers().clone();
    let Ok(Form(form)) = Form::<F>::from_request(request, &()).await else {
        return Err(say(StatusCode::BAD_REQUEST, |t| {
            (t.common.refused, t.common.unreadable_form)
        }));
    };
    let session = match pages.session(&headers).await {
        Ok(Some(session)) => session,
        Ok(None) => return Err(sign_in(UserCode::parse(form.user_code()).as_ref())),
        Err(()) => return Err(unavailable()),
    };
    if !csrf::verify(session.csrf_secret(), F::ID, form.csrf()) {
        return Err(say(StatusCode::FORBIDDEN, |t| {
            (t.common.refused, t.common.expired_form)
        }));
    }
    Ok(Posted {
        devices: devices.clone(),
        authorizer: authorizer.clone(),
        ip,
        headers,
        session,
        form,
    })
}

#[derive(Deserialize)]
struct EntryForm {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    user_code: String,
}

impl DeviceForm for EntryForm {
    const ID: &str = ENTRY;
    fn csrf(&self) -> &str {
        &self.csrf
    }
    fn user_code(&self) -> &str {
        &self.user_code
    }
}

/// `POST /device`: looks the code up and asks whether to allow its device.
pub(super) async fn enter(State(pages): State<Pages>, request: Request) -> Response {
    let posted = match posted::<EntryForm>(&pages, request).await {
        Ok(posted) => posted,
        Err(refused) => return refused,
    };
    let Posted {
        devices,
        session,
        form,
        ip,
        ..
    } = &posted;
    match devices.look_up(&form.user_code, session.id, *ip).await {
        Ok(Some((code, request))) => {
            confirm_page(&pages, &posted.authorizer, session, &code, request).await
        }
        Ok(None) => {
            let typed = form.user_code.chars().take(20).collect();
            entry_page(session, typed, true)
        }
        Err(error) => refused(error),
    }
}

/// Asks whether to allow the device that shows `code`.
async fn confirm_page(
    pages: &Pages,
    authorizer: &Authorizer,
    session: &Session,
    code: &UserCode,
    request: DeviceRequest,
) -> Response {
    let account = match pages.0.accounts.get(session.account).await {
        Ok(Some(account)) => account,
        Ok(None) => return sign_in(Some(code)),
        Err(error) => return failed(&error),
    };
    let memberships = match authorizer.memberships(account.id).await {
        Ok(memberships) => memberships,
        Err(error) => return failed(&error),
    };
    if memberships.is_empty() {
        return say(StatusCode::FORBIDDEN, |t| t.device.no_household);
    }
    let households: Vec<HouseholdChoice> = memberships
        .into_iter()
        .filter(|membership| membership.accepts(session.auth_time))
        .map(|membership| HouseholdChoice {
            id: membership.household.to_string(),
            name: membership.name,
        })
        .collect();
    // Every household signed the person out since this sign-in.
    if households.is_empty() {
        return sign_in(Some(code));
    }
    let Some(id) = super::pending_id() else {
        return unavailable();
    };
    // The answer goes to the request that was shown, whatever the form says.
    let pending = json!({ "device": URL_SAFE_NO_PAD.encode(&request.id) });
    if let Err(error) = pages.0.sessions.put_pending(session.id, &id, pending).await {
        return failed(&error);
    }
    let t = texts::current();
    let page = ConfirmPage {
        t,
        code: code.display(),
        client_name: request.client.name,
        display_name: account.display_name,
        username: account.username,
        scopes: request
            .scopes
            .into_iter()
            .filter_map(|scope| match scope.as_str() {
                "photos:read" => Some(t.device.photos.to_owned()),
                "music:read" => Some(t.device.music.to_owned()),
                "profile" => Some(t.device.names.to_owned()),
                // Only opens what `profile` says.
                "openid" => None,
                _ => Some(scope),
            })
            .collect(),
        households,
        csrf: csrf::token(session.csrf_secret(), DECISION),
        request: id,
    };
    render(&page, StatusCode::OK)
}

#[derive(Deserialize)]
struct DecisionForm {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    request: String,
    /// Fills in the code again after another sign-in; the answer never goes by it.
    #[serde(default)]
    user_code: String,
    #[serde(default)]
    household: String,
    #[serde(default)]
    decision: String,
}

impl DeviceForm for DecisionForm {
    const ID: &str = DECISION;
    fn csrf(&self) -> &str {
        &self.csrf
    }
    fn user_code(&self) -> &str {
        &self.user_code
    }
}

/// `POST /device/decision`: the person's answer.
pub(super) async fn decide(State(pages): State<Pages>, request: Request) -> Response {
    let Posted {
        devices,
        headers,
        session,
        form,
        ..
    } = match posted::<DecisionForm>(&pages, request).await {
        Ok(posted) => posted,
        Err(refused) => return refused,
    };
    let code = UserCode::parse(&form.user_code);
    if form.decision == "switch" {
        return super::end_session(&pages, &headers, &sign_in_location(code.as_ref())).await;
    }
    let pending = match pages
        .0
        .sessions
        .take_pending(session.id, &form.request)
        .await
    {
        Ok(pending) => pending,
        Err(error) => return failed(&error),
    };
    let Some(id) = pending.and_then(|pending| {
        let id = pending.value.get("device")?.as_str()?;
        URL_SAFE_NO_PAD.decode(id).ok()
    }) else {
        return gone();
    };
    if form.decision != "allow" {
        return match devices.deny(&id).await {
            Ok(true) => say(StatusCode::OK, |t| t.device.refused),
            Ok(false) => gone(),
            Err(error) => refused(error),
        };
    }
    let Ok(household) = form.household.parse() else {
        return gone();
    };
    let approval = Approval::new(session.account, household, session.id, session.auth_time);
    match devices.approve(&id, &approval).await {
        Ok(Decided::Approved) => say(StatusCode::OK, |t| t.device.allowed),
        Ok(Decided::Gone) => gone(),
        Ok(Decided::NotAllowed) => sign_in(code.as_ref()),
        Err(error) => refused(error),
    }
}
