//! `/invite/{token}` (the `accounts` spec, "Invitation acceptance"): a
//! signed-in account confirms and joins; a visitor creates an account,
//! joins, and continues on `/account/security` with a restricted session to
//! add a passkey or a password. Every invalid token shows the same page, and
//! only invalid ones count against `invite:ip`.

use askama::Template;
use axum::Form;
use axum::extract::{FromRequest, Path, Request, State};
use axum::http::StatusCode;
use axum::response::Response;
use serde::Deserialize;
use stube_sdk::Role;

use super::{Pages, csrf, login_link, message, page_not_found, rate_limited, render, unavailable};
use crate::accounts::{AccountError, NewAccount};
use crate::authn::login::LoginError;
use crate::authn::throttle::Reservation;
use crate::invitations::{Invitations, Preview};

/// The CSRF form ID of the signed-in confirmation.
const FORM: &str = "invite";

#[derive(Template)]
#[template(path = "invite.html")]
struct InvitePage {
    household: String,
    role: &'static str,
    action: String,
    /// The CSRF token when signed in; empty for a visitor.
    csrf: String,
    signed_in: bool,
    passkeys_available: bool,
    login_link: String,
    message: Option<String>,
    username: String,
    display_name: String,
}

const fn role_name(role: Role) -> &'static str {
    match role {
        Role::Owner => "an owner",
        Role::Admin => "an admin",
        Role::Member => "a member",
        Role::Guest => "a guest",
    }
}

/// The one page for every invalid token.
fn invalid() -> Response {
    message(
        StatusCode::NOT_FOUND,
        "This invitation is not valid",
        "It may have expired, been revoked or been used. Ask for a new link.",
    )
}

/// The invitations service, and a counted attempt from the client IP.
async fn attempt(
    pages: &Pages,
    ip: Option<std::net::IpAddr>,
) -> Result<(Invitations, std::net::IpAddr, Reservation), Response> {
    let Some(invitations) = pages.0.invitations.clone() else {
        return Err(page_not_found().await);
    };
    let Some(ip) = ip else {
        return Err(unavailable());
    };
    match pages.0.login.invite_attempt(ip).await {
        Ok(reservation) => Ok((invitations, ip, reservation)),
        Err(LoginError::RateLimited(limited)) => Err(rate_limited(&limited)),
        Err(error) => {
            tracing::error!(%error, "invitation attempt could not be counted");
            Err(unavailable())
        }
    }
}

impl InvitePage {
    fn new(pages: &Pages, token: &str, preview: Preview) -> Self {
        let action = format!("/invite/{token}");
        Self {
            household: preview.household_name,
            role: role_name(preview.role),
            login_link: login_link(&action),
            action,
            csrf: String::new(),
            signed_in: false,
            passkeys_available: pages.0.passkeys.available(),
            message: None,
            username: String::new(),
            display_name: String::new(),
        }
    }
}

/// `GET /invite/{token}`.
pub(super) async fn page(
    State(pages): State<Pages>,
    Path(InvitePath { token }): Path<InvitePath>,
    request: Request,
) -> Response {
    let ip = pages.request_ip(&request);
    let headers = request.headers().clone();
    let (invitations, _, reservation) = match attempt(&pages, ip).await {
        Ok(attempt) => attempt,
        Err(response) => return response,
    };
    let preview = match invitations.preview(&token).await {
        Ok(Some(preview)) => preview,
        Ok(None) => return invalid(),
        Err(error) => {
            // A failure of ours is not a guess.
            tracing::error!(%error, "could not read an invitation");
            pages.0.login.release(reservation).await;
            return unavailable();
        }
    };
    pages.0.login.release(reservation).await;
    let mut page = InvitePage::new(&pages, &token, preview);
    match pages.session(&headers).await {
        Ok(Some(session)) => {
            page.signed_in = true;
            page.csrf = csrf::token(session.csrf_secret(), FORM);
        }
        Ok(None) => {}
        Err(()) => return unavailable(),
    }
    render(&page, StatusCode::OK)
}

/// The invitation's path, by name: the server mounts this page under its own
/// catch-all, whose parameter axum passes along too.
#[derive(Deserialize)]
pub(super) struct InvitePath {
    token: String,
}

#[derive(Deserialize)]
struct InviteForm {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    display_name: String,
}

/// `POST /invite/{token}`: joins as the signed-in account, or creates one.
pub(super) async fn submit(
    State(pages): State<Pages>,
    Path(InvitePath { token }): Path<InvitePath>,
    request: Request,
) -> Response {
    let ip = pages.request_ip(&request);
    let headers = request.headers().clone();
    let (invitations, ip, reservation) = match attempt(&pages, ip).await {
        Ok(attempt) => attempt,
        Err(response) => return response,
    };
    let Ok(session) = pages.session(&headers).await else {
        pages.0.login.release(reservation).await;
        return unavailable();
    };
    let Ok(Form(form)) = Form::<InviteForm>::from_request(request, &()).await else {
        pages.0.login.release(reservation).await;
        return message(
            StatusCode::BAD_REQUEST,
            "Request refused",
            "This form could not be read. Reload the page and try again.",
        );
    };
    if let Some(session) = session {
        if !csrf::verify(session.csrf_secret(), FORM, &form.csrf) {
            pages.0.login.release(reservation).await;
            return message(
                StatusCode::FORBIDDEN,
                "Request refused",
                "This form has expired. Reload the page and try again.",
            );
        }
        return match invitations.accept(&token, session.account).await {
            Ok(_) => {
                pages.0.login.release(reservation).await;
                joined()
            }
            Err(AccountError::NotFound) => invalid(),
            Err(AccountError::AlreadyMember) => {
                pages.0.login.release(reservation).await;
                message(
                    StatusCode::CONFLICT,
                    "You are already a member",
                    "Your account already belongs to this household.",
                )
            }
            Err(AccountError::Forbidden) => {
                pages.0.login.release(reservation).await;
                message(
                    StatusCode::FORBIDDEN,
                    "This account cannot join",
                    "This account may not join households.",
                )
            }
            Err(error) => {
                tracing::error!(%error, "could not accept an invitation");
                pages.0.login.release(reservation).await;
                unavailable()
            }
        };
    }
    let new = NewAccount::person(&form.username, &form.display_name);
    match invitations.join(&token, new).await {
        Ok((account, _)) => {
            pages.0.login.release(reservation).await;
            pages
                .signed_in(account, Vec::new(), true, ip, &headers, "/account/security")
                .await
        }
        Err(AccountError::NotFound) => invalid(),
        Err(
            error @ (AccountError::InvalidUsername
            | AccountError::InvalidDisplayName
            | AccountError::UsernameTaken),
        ) => {
            pages.0.login.release(reservation).await;
            retry(&pages, &invitations, &token, form, &error).await
        }
        Err(error) => {
            tracing::error!(%error, "could not join with an invitation");
            pages.0.login.release(reservation).await;
            unavailable()
        }
    }
}

fn joined() -> Response {
    message(
        StatusCode::OK,
        "You joined the household",
        "Open Stube to see it. You can switch households from your account menu.",
    )
}

/// The visitor form again, with what went wrong.
async fn retry(
    pages: &Pages,
    invitations: &Invitations,
    token: &str,
    form: InviteForm,
    error: &AccountError,
) -> Response {
    let preview = match invitations.preview(token).await {
        Ok(Some(preview)) => preview,
        Ok(None) => return invalid(),
        Err(error) => {
            tracing::error!(%error, "could not read an invitation");
            return unavailable();
        }
    };
    let (status, note) = match error {
        AccountError::UsernameTaken => (
            StatusCode::CONFLICT,
            "That username is taken. Choose another one.",
        ),
        AccountError::InvalidUsername => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "Use 1 to 64 characters from a-z, 0-9, dot, underscore and hyphen for the username.",
        ),
        _ => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "Enter your name (up to 200 characters).",
        ),
    };
    let mut page = InvitePage::new(pages, token, preview);
    page.message = Some(note.into());
    page.username = form.username;
    page.display_name = form.display_name;
    render(&page, status)
}
