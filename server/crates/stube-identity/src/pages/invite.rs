//! `/invite/{token}` (the `accounts` spec, "Invitation acceptance"): a
//! signed-in account confirms and joins; a visitor creates an account,
//! joins, and continues on `/account/security` with a restricted session to
//! add a passkey or a password. Every invalid token shows the same page, and
//! only invalid ones count against `invite:ip`.

use askama::Template;
use axum::Form;
use axum::Json;
use axum::extract::{FromRequest, Path, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use serde_json::json;
use stube_sdk::{AccountId, Role};
use uuid::Uuid;
use webauthn_rs::prelude::RegisterPublicKeyCredential;
use zeroize::Zeroizing;

use super::{
    Pages, RECOVERY_OFFER, csrf, json_error, json_rate_limited, json_registration_unavailable,
    json_unavailable, login_link, message, page_not_found, rate_limited, render, unavailable,
};
use crate::accounts::{AccountError, NewAccount, normalize_display_name, normalize_username};
use crate::authn::login::LoginError;
use crate::authn::passkey::{CeremonyId, PasskeyError};
use crate::authn::password::PasswordError;
use crate::authn::session::Amr;
use crate::authn::throttle::Reservation;
use crate::authn::totp::TotpSecret;
use crate::invitations::{FirstMethod, Invitations, Preview};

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
    totp_secret: String,
    totp_uri: String,
    enrolment: String,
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
            totp_secret: String::new(),
            totp_uri: String::new(),
            enrolment: String::new(),
        }
    }

    /// Shows the authenticator key a new account enrols with: `secret`, or a new one.
    /// `false` when none could be made.
    fn offer_key(&mut self, pages: &Pages, token: &str, secret: Option<TotpSecret>) -> bool {
        let Some(secret) = secret.or_else(|| TotpSecret::generate().ok()) else {
            return false;
        };
        let Ok(sealed) =
            pages
                .0
                .sealer
                .seal(ENROLMENT_PURPOSE, token.as_bytes(), secret.as_bytes())
        else {
            return false;
        };
        self.enrolment = URL_SAFE_NO_PAD.encode(sealed);
        self.totp_secret = secret.to_base32();
        self.totp_uri = secret.provisioning_uri("Stube");
        true
    }
}

/// `Sealer` purpose of the authenticator key on an invitation page; the context is the
/// invitation's token, so a sealed key works only with the link that showed it.
const ENROLMENT_PURPOSE: &str = "identity/totp-invite-enrolment/v1";

fn open_key(pages: &Pages, token: &str, field: &str) -> Option<TotpSecret> {
    let sealed = URL_SAFE_NO_PAD.decode(field).ok()?;
    let bytes = Zeroizing::new(
        pages
            .0
            .sealer
            .open(ENROLMENT_PURPOSE, token.as_bytes(), &sealed)
            .ok()?,
    );
    TotpSecret::from_bytes(&bytes)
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
        Ok(None) => {
            if !page.offer_key(&pages, &token, None) {
                return unavailable();
            }
        }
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
    #[serde(default)]
    password: String,
    #[serde(default)]
    code: String,
    #[serde(default)]
    enrolment: String,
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
    let response = with_password(&pages, &invitations, &token, form, ip, &headers).await;
    count_dead_links(&pages, reservation, response).await
}

/// Gives the attempt back unless the link was dead: only guesses count against the address.
async fn count_dead_links(pages: &Pages, reservation: Reservation, response: Response) -> Response {
    if response.status() != StatusCode::NOT_FOUND {
        pages.0.login.release(reservation).await;
    }
    response
}

/// Why the form of a visitor is shown again.
enum Refused {
    /// The link is dead.
    Link,
    /// Something the visitor can put right.
    Form(StatusCode, &'static str),
    /// The server could not do it.
    Server,
}

impl Refused {
    fn account(error: &AccountError) -> Self {
        match error {
            AccountError::NotFound => Self::Link,
            AccountError::UsernameTaken => Self::Form(
                StatusCode::CONFLICT,
                "That username is taken. Choose another one.",
            ),
            AccountError::InvalidUsername => Self::Form(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Use 1 to 64 characters from a-z, 0-9, dot, underscore and hyphen for the username.",
            ),
            AccountError::InvalidDisplayName => Self::Form(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Enter your name (up to 200 characters).",
            ),
            AccountError::CredentialInUse => Self::Form(
                StatusCode::CONFLICT,
                "That passkey is already in use. Try again with a new one.",
            ),
            error => {
                tracing::error!(%error, "could not join with an invitation");
                Self::Server
            }
        }
    }
}

/// The username and name of `form` as an account would hold them, while the name is free.
async fn free_name(
    pages: &Pages,
    username: &str,
    display_name: &str,
) -> Result<NewAccount, Refused> {
    let username = normalize_username(username).map_err(|error| Refused::account(&error))?;
    let display_name =
        normalize_display_name(display_name).map_err(|error| Refused::account(&error))?;
    match pages.0.accounts.id_by_username(&username).await {
        Ok(None) => Ok(NewAccount::person(&username, &display_name)),
        Ok(Some(_)) => Err(Refused::account(&AccountError::UsernameTaken)),
        Err(error) => Err(Refused::account(&error)),
    }
}

/// Creates the account of a visitor who chose a password, and signs them in.
async fn with_password(
    pages: &Pages,
    invitations: &Invitations,
    token: &str,
    form: InviteForm,
    ip: std::net::IpAddr,
    headers: &HeaderMap,
) -> Response {
    let preview = match invitations.preview(token).await {
        Ok(Some(preview)) => preview,
        Ok(None) => return invalid(),
        Err(error) => {
            tracing::error!(%error, "could not read an invitation");
            return unavailable();
        }
    };
    let secret = open_key(pages, token, &form.enrolment);
    let joined = async {
        // The form this server renders always carries a key; one from before an update does not.
        if form.password.is_empty() && form.enrolment.is_empty() {
            return Err(Refused::Form(
                StatusCode::UNPROCESSABLE_ENTITY,
                "This page was out of date, so it has been reloaded. Nothing was saved. Add a \
                 passkey, or a password with the code from your authenticator.",
            ));
        }
        if form.password.is_empty() {
            return Err(Refused::Form(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Add a passkey, or a password with the code from your authenticator.",
            ));
        }
        let Some(secret) = &secret else {
            return Err(Refused::Form(
                StatusCode::UNPROCESSABLE_ENTITY,
                "This form has expired. Set up your authenticator with the new key.",
            ));
        };
        let new = free_name(pages, &form.username, &form.display_name).await?;
        let password = pages
            .0
            .login
            .passwords()
            .prepare_first(AccountId::new(), &form.password, secret, &form.code)
            .await
            .map_err(|error| match error {
                PasswordError::TooShort => Refused::Form(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Use at least 12 characters for the password.",
                ),
                PasswordError::TooLong => Refused::Form(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "Use at most 128 characters for the password.",
                ),
                PasswordError::InvalidTotpCode => Refused::Form(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "That code does not match. Enter the number your authenticator shows now.",
                ),
                error => {
                    tracing::error!(%error, "could not prepare a password");
                    Refused::Server
                }
            })?;
        invitations
            .join(token, new, FirstMethod::Password(password))
            .await
            .map_err(|error| Refused::account(&error))
    }
    .await;
    match joined {
        Ok((account, _)) => {
            pages
                .signed_in(
                    account,
                    vec![Amr::Pwd, Amr::Otp],
                    false,
                    ip,
                    headers,
                    RECOVERY_OFFER,
                )
                .await
        }
        Err(Refused::Link) => invalid(),
        Err(Refused::Server) => unavailable(),
        Err(Refused::Form(status, note)) => {
            let mut page = InvitePage::new(pages, token, preview);
            if !page.offer_key(pages, token, secret) {
                return unavailable();
            }
            // The same sealed key goes back, so the authenticator stays set up.
            if !form.enrolment.is_empty() && open_key(pages, token, &form.enrolment).is_some() {
                page.enrolment = form.enrolment;
            }
            page.message = Some(note.into());
            page.username = form.username;
            page.display_name = form.display_name;
            render(&page, status)
        }
    }
}

#[derive(Deserialize)]
struct SignUpStart {
    username: String,
    display_name: String,
}

#[derive(Deserialize)]
struct SignUpFinish {
    ceremony: Uuid,
    credential: RegisterPublicKeyCredential,
}

fn refused_json(refused: &Refused) -> Response {
    match refused {
        Refused::Link => json_error(StatusCode::NOT_FOUND, "This invitation is not valid."),
        Refused::Form(status, note) => json_error(*status, note),
        Refused::Server => json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "A passkey cannot be added right now.",
        ),
    }
}

async fn live_invitation(invitations: &Invitations, token: &str) -> Result<(), Refused> {
    match invitations.preview(token).await {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(Refused::Link),
        Err(error) => Err(Refused::account(&error)),
    }
}

/// `POST /invite/{token}/passkey/start`: a passkey for an account that does not exist yet.
pub(super) async fn passkey_start(
    State(pages): State<Pages>,
    Path(InvitePath { token }): Path<InvitePath>,
    request: Request,
) -> Response {
    let ip = pages.request_ip(&request);
    let (invitations, ip, reservation) = match attempt(&pages, ip).await {
        Ok(attempt) => attempt,
        Err(response) => return response,
    };
    let response = async {
        let Ok(Json(who)) = Json::<SignUpStart>::from_request(request, &()).await else {
            return json_error(StatusCode::BAD_REQUEST, "This form could not be read.");
        };
        if let Err(refused) = live_invitation(&invitations, &token).await {
            return refused_json(&refused);
        }
        match pages.0.login.passkey_start(ip).await {
            Ok(()) => {}
            Err(LoginError::RateLimited(limited)) => return json_rate_limited(&limited),
            Err(error) => return json_unavailable(&error),
        }
        let new = match free_name(&pages, &who.username, &who.display_name).await {
            Ok(new) => new,
            Err(refused) => return refused_json(&refused),
        };
        match pages
            .0
            .passkeys
            .start_sign_up(&new.username, &new.display_name, &token)
            .await
        {
            Ok((ceremony, options)) => {
                Json(json!({ "ceremony": ceremony.uuid(), "options": options })).into_response()
            }
            Err(error) => json_registration_unavailable(&error),
        }
    }
    .await;
    count_dead_links(&pages, reservation, response).await
}

/// `POST /invite/{token}/passkey/finish`: saves the account with its passkey and signs in.
pub(super) async fn passkey_finish(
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
    let response = async {
        let Ok(Json(finish)) = Json::<SignUpFinish>::from_request(request, &()).await else {
            return json_error(StatusCode::BAD_REQUEST, "That passkey could not be added.");
        };
        if let Err(refused) = live_invitation(&invitations, &token).await {
            return refused_json(&refused);
        }
        let (new, method) = match pages
            .0
            .passkeys
            .finish_sign_up(
                CeremonyId::from_uuid(finish.ceremony),
                &token,
                &finish.credential,
            )
            .await
        {
            Ok(verified) => verified,
            Err(PasskeyError::CeremonyInvalid | PasskeyError::RegistrationFailed(_)) => {
                return json_error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "That passkey could not be added. Try again.",
                );
            }
            Err(error) => return json_registration_unavailable(&error),
        };
        let account = match invitations.join(&token, new, method).await {
            Ok((account, _)) => account,
            Err(error) => return refused_json(&Refused::account(&error)),
        };
        let now = pages.0.clock.now();
        match pages
            .start_session(account, vec![Amr::Hwk], false, now, ip, &headers)
            .await
        {
            Some(cookie) => (
                [(header::SET_COOKIE, cookie)],
                Json(json!({ "redirect": RECOVERY_OFFER })),
            )
                .into_response(),
            None => json_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "Your account is set up. Sign in with your passkey.",
            ),
        }
    }
    .await;
    count_dead_links(&pages, reservation, response).await
}

#[derive(Template)]
#[template(path = "joined.html")]
struct JoinedPage;

fn joined() -> Response {
    render(&JoinedPage, StatusCode::OK)
}
