//! `/oauth/authorize`: the browser side of the authorization code flow
//! (the `oidc-provider` spec). `GET` validates the request, sends the person
//! to sign in when needed, and either issues a code or shows the
//! "Continue as" page (first-party clients) or the consent page (others).
//! The page's form posts back to `/oauth/authorize`; the request itself
//! waits in the session (design.md §10) under an ID the form carries.

use askama::Template;
use axum::Form;
use axum::extract::{FromRequest, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;
use serde_json::json;
use stube_sdk::HouseholdId;
use stube_sdk::principal::Role;
use url::Url;

use super::{Pages, csrf, message, rate_limited, unavailable};
use crate::accounts::Account;
use crate::authn::session::Session;
use crate::crypto::fill_random;
use crate::oauth::authorize::{
    AuthorizeRequest, Authorizer, CORE_ADMIN, CodeGrant, ErrorRedirect, INSTANCE_ADMIN, Membership,
    RESUME_SIGN_IN_GRACE, Rejection,
};
use crate::oauth::clients::ClientKind;

/// The CSRF form ID of the authorization page.
const FORM: &str = "authorize";

/// Where sign-in may return to: only a resumed authorization request.
#[must_use]
pub(super) fn valid_next(next: &str) -> Option<&str> {
    (next.starts_with("/oauth/authorize?") && !next.contains(|c: char| c == '\\' || c.is_control()))
        .then_some(next)
}

fn error_page(detail: &str) -> Response {
    message(StatusCode::BAD_REQUEST, "Authorization failed", detail)
}

fn to_client(location: &str) -> Response {
    // 303: the decision is a POST, and the client's redirect takes a GET.
    Redirect::to(location).into_response()
}

fn oauth_error(error: &ErrorRedirect) -> Response {
    to_client(&error.location())
}

/// The response for a request that cannot proceed.
fn rejected(rejection: Rejection) -> Response {
    match rejection {
        Rejection::Page(detail) => error_page(&detail),
        Rejection::Redirect(error) => oauth_error(&error),
        Rejection::RateLimited(limited) => rate_limited(&limited),
        Rejection::Unavailable(error) => {
            tracing::error!(%error, "authorization request failed");
            unavailable()
        }
    }
}

/// `GET /oauth/authorize`.
pub(super) async fn authorize(State(pages): State<Pages>, request: Request) -> Response {
    let Some(authorizer) = pages.0.authorizer.clone() else {
        return super::page_not_found().await;
    };
    let Some(ip) = pages.request_ip(&request) else {
        return unavailable();
    };
    let query = request.uri().query().unwrap_or_default().to_owned();
    let req = match authorizer.validate(&query, ip).await {
        Ok(req) => req,
        Err(rejection) => return rejected(rejection),
    };
    let Ok(session) = pages.session(request.headers()).await else {
        return unavailable();
    };
    let now = pages.0.clock.now();
    let signed_in_after = authorizer.sign_in_marked_at(&query);
    let session = match session {
        Some(session) => {
            let stale = req.prompt.login
                || req
                    .max_age
                    .is_some_and(|max| now - session.auth_time > time::Duration::seconds(max));
            // The sign-in the person was sent to for this request, and only
            // shortly after it; `max_age` above already accepts any session
            // young enough.
            let resumed = signed_in_after.is_some_and(|at| session.auth_time >= at)
                && now - session.auth_time <= RESUME_SIGN_IN_GRACE;
            (!stale || resumed).then_some(session)
        }
        None => None,
    };
    let Some(session) = session else {
        if req.prompt.none {
            return oauth_error(&req.error(
                authorizer.issuer(),
                "login_required",
                "the person must sign in",
            ));
        }
        let next = format!("/oauth/authorize?{}", authorizer.mark_sign_in(&query));
        let next: String = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("next", &next)
            .finish();
        return Redirect::to(&format!("/login?{next}")).into_response();
    };
    proceed(&pages, &authorizer, &req, &session, &query).await
}

/// The account of `session` and the households a grant may be bound to,
/// or the response refusing the request.
async fn subject(
    pages: &Pages,
    authorizer: &Authorizer,
    req: &AuthorizeRequest,
    session: &Session,
) -> Result<(Account, Vec<Membership>), Response> {
    let denied = |description| {
        Err(oauth_error(&req.error(
            authorizer.issuer(),
            "access_denied",
            description,
        )))
    };
    let account = match pages.0.accounts.get(session.account).await {
        Ok(Some(account)) => account,
        Ok(None) => return Err(Redirect::to("/login").into_response()),
        Err(error) => {
            tracing::error!(%error, "could not read the account");
            return Err(unavailable());
        }
    };
    if req.instance_admin() {
        if !account.instance_admin {
            return denied("the account does not administer this instance");
        }
        return Ok((account, Vec::new()));
    }
    let mut memberships = match authorizer.memberships(account.id).await {
        Ok(memberships) => memberships,
        Err(error) => {
            tracing::error!(%error, "could not read memberships");
            return Err(unavailable());
        }
    };
    if let Some(household) = req.household {
        memberships.retain(|m| m.household == household);
    }
    if memberships.is_empty() {
        return denied("the account is not a member of an active household");
    }
    Ok((account, memberships))
}

async fn proceed(
    pages: &Pages,
    authorizer: &Authorizer,
    req: &AuthorizeRequest,
    session: &Session,
    query: &str,
) -> Response {
    let (account, memberships) = match subject(pages, authorizer, req, session).await {
        Ok(subject) => subject,
        Err(refused) => return refused,
    };
    let first_party = req.client.kind == ClientKind::FirstParty;
    // A third-party client within an existing grant needs no page. Grants
    // say nothing about `/mcp`, whose approval the MCP consent extension
    // records (design.md §6), so an `/mcp` request always asks.
    if !first_party
        && !req.prompt.consent
        && req.resource == authorizer.api_resource()
        && let [membership] = memberships.as_slice()
    {
        let scopes = req.scopes_for(Some(membership.role));
        match authorizer
            .granted(account.id, &req.client.id, membership.household)
            .await
        {
            Ok(Some(granted)) if scopes.iter().all(|s| granted.contains(s)) => {
                return issue(
                    authorizer,
                    req,
                    session,
                    Some(membership.household),
                    &scopes,
                )
                .await;
            }
            Ok(_) => {}
            Err(error) => {
                tracing::error!(%error, "could not read consent grants");
                return unavailable();
            }
        }
    }
    if req.prompt.none {
        let error = if first_party || memberships.len() > 1 {
            "interaction_required"
        } else {
            "consent_required"
        };
        return oauth_error(&req.error(
            authorizer.issuer(),
            error,
            "the person must confirm this request",
        ));
    }
    let mut id = [0u8; 16];
    if fill_random(&mut id).is_err() {
        return unavailable();
    }
    let id = base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, id);
    let clean = authorizer.without_marker(query);
    if let Err(error) = pages
        .0
        .sessions
        .put_pending(session.id, &id, json!({ "query": clean }))
        .await
    {
        tracing::error!(%error, "could not keep the authorization request");
        return unavailable();
    }
    authorization_page(req, &account, &memberships, session, &id)
}

struct HouseholdChoice {
    id: String,
    name: String,
}

#[derive(Template)]
#[template(path = "authorize.html")]
struct AuthorizePage {
    first_party: bool,
    client_name: String,
    redirect_host: String,
    unverified: bool,
    display_name: String,
    username: String,
    scopes: Vec<String>,
    admin_notes: Vec<&'static str>,
    households: Vec<HouseholdChoice>,
    csrf: String,
    request: String,
}

/// What the person is told a scope grants.
fn describe(scope: &str) -> String {
    match scope {
        "openid" => "Confirm who you are".into(),
        "profile" => "See your name and username".into(),
        "email" => "See your email address".into(),
        "offline_access" => "Stay signed in when you are not using it".into(),
        "core:read" => "See your household and its members".into(),
        "core:write" => "Change your household's settings".into(),
        CORE_ADMIN => "Administer your household (core:admin)".into(),
        INSTANCE_ADMIN => "Administer this Stube (instance:admin)".into(),
        other => match other.rsplit_once(':') {
            Some((module, "read")) => format!("See your {module}"),
            Some((module, "write")) => format!("Change your {module}"),
            _ => other.into(),
        },
    }
}

fn authorization_page(
    req: &AuthorizeRequest,
    account: &Account,
    memberships: &[Membership],
    session: &Session,
    id: &str,
) -> Response {
    let first_party = req.client.kind == ClientKind::FirstParty;
    let redirect = Url::parse(&req.redirect_uri).ok();
    let admin = |role: Role| matches!(role, Role::Owner | Role::Admin);
    let mut admin_notes = Vec::new();
    if req.instance_admin() {
        admin_notes.push(
            "This application gets instance administration rights (instance:admin): \
             it can manage every account and household on this Stube.",
        );
    }
    if req.scopes.iter().any(|s| s == CORE_ADMIN) && memberships.iter().any(|m| admin(m.role)) {
        admin_notes.push(
            "This application gets household administration rights (core:admin): \
             it can manage members, invitations and settings.",
        );
    }
    let page = AuthorizePage {
        first_party,
        client_name: req.client.name.clone(),
        redirect_host: redirect
            .as_ref()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_else(|| req.redirect_uri.clone()),
        unverified: matches!(req.client.kind, ClientKind::Dynamic | ClientKind::Cimd),
        display_name: account.display_name.clone(),
        username: account.username.clone(),
        // `core:admin` only where the person could receive it.
        scopes: if memberships.iter().any(|m| admin(m.role)) {
            req.scopes.clone()
        } else {
            req.scopes_for(None)
        }
        .iter()
        .map(|s| describe(s))
        .collect(),
        admin_notes,
        households: memberships
            .iter()
            .map(|m| HouseholdChoice {
                id: m.household.to_string(),
                name: m.name.clone(),
            })
            .collect(),
        csrf: csrf::token(session.csrf_secret(), FORM),
        request: id.to_owned(),
    };
    let mut response = super::render(&page, StatusCode::OK);
    // The form's answer redirects to the client; `form-action` must allow
    // that target (design.md §10).
    if let Some(source) = redirect.as_ref().map(form_action_source)
        && let Ok(csp) = HeaderValue::from_str(&super::CSP.replace(
            "form-action 'self'",
            &format!("form-action 'self' {source}"),
        ))
    {
        response
            .headers_mut()
            .insert(header::CONTENT_SECURITY_POLICY, csp);
    }
    response
}

/// The CSP source of a redirect: its origin, or its scheme for a
/// private-use URI.
fn form_action_source(url: &Url) -> String {
    match url.origin() {
        origin @ url::Origin::Tuple(..) => origin.ascii_serialization(),
        url::Origin::Opaque(_) => format!("{}:", url.scheme()),
    }
}

#[derive(Deserialize)]
struct DecisionForm {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    request: String,
    #[serde(default)]
    household: Option<String>,
    #[serde(default)]
    decision: String,
}

/// `POST /oauth/authorize`: the person's answer on the page.
pub(super) async fn decide(State(pages): State<Pages>, request: Request) -> Response {
    let Some(authorizer) = pages.0.authorizer.clone() else {
        return super::page_not_found().await;
    };
    let Some(ip) = pages.request_ip(&request) else {
        return unavailable();
    };
    let session = match super::require_session(&pages, request.headers()).await {
        Ok(session) => session,
        Err(refused) => return refused,
    };
    let Ok(Form(form)) = Form::<DecisionForm>::from_request(request, &()).await else {
        return error_page("The form was incomplete.");
    };
    if !csrf::verify(session.csrf_secret(), FORM, &form.csrf) {
        return message(
            StatusCode::FORBIDDEN,
            "Request refused",
            "This form has expired. Reload the page and try again.",
        );
    }
    let query = match pending_query(&pages, &session, &form.request).await {
        Ok(query) => query,
        Err(refused) => return refused,
    };
    let req = match authorizer.validate(&query, ip).await {
        Ok(req) => req,
        Err(rejection) => {
            // A passing failure keeps the request for another try.
            if matches!(
                rejection,
                Rejection::RateLimited(_) | Rejection::Unavailable(_)
            ) && let Err(error) = pages
                .0
                .sessions
                .put_pending(session.id, &form.request, json!({ "query": query }))
                .await
            {
                tracing::error!(%error, "could not keep the authorization request");
            }
            return rejected(rejection);
        }
    };
    if form.decision != "allow" {
        return oauth_error(&req.error(
            authorizer.issuer(),
            "access_denied",
            "the person declined the request",
        ));
    }
    let (_, memberships) = match subject(&pages, &authorizer, &req, &session).await {
        Ok(subject) => subject,
        Err(refused) => return refused,
    };
    if req.instance_admin() {
        return issue(&authorizer, &req, &session, None, &req.scopes).await;
    }
    let chosen = match memberships.as_slice() {
        [only] => Some(only),
        _ => form
            .household
            .as_deref()
            .and_then(|h| h.parse::<HouseholdId>().ok())
            .and_then(|h| memberships.iter().find(|m| m.household == h)),
    };
    let Some(membership) = chosen else {
        return oauth_error(&req.error(
            authorizer.issuer(),
            "access_denied",
            "no household of the account was chosen",
        ));
    };
    let scopes = req.scopes_for(Some(membership.role));
    if req.client.kind != ClientKind::FirstParty
        && let Err(error) = authorizer
            .record_grant(
                session.account,
                &req.client.id,
                membership.household,
                &scopes,
            )
            .await
    {
        tracing::error!(%error, "could not record a consent grant");
        return oauth_error(&req.error(
            authorizer.issuer(),
            "server_error",
            "the grant could not be recorded",
        ));
    }
    issue(
        &authorizer,
        &req,
        &session,
        Some(membership.household),
        &scopes,
    )
    .await
}

/// Removes and returns the query of the pending request `id`, or the
/// answer when it is gone.
async fn pending_query(pages: &Pages, session: &Session, id: &str) -> Result<String, Response> {
    let expired =
        || error_page("This request has expired. Return to the application and start again.");
    match pages.0.sessions.take_pending(session.id, id).await {
        Ok(Some(pending)) => pending
            .get("query")
            .and_then(|q| q.as_str())
            .map(str::to_owned)
            .ok_or_else(expired),
        Ok(None) => Err(expired()),
        Err(error) => {
            tracing::error!(%error, "could not read the authorization request");
            Err(unavailable())
        }
    }
}

async fn issue(
    authorizer: &Authorizer,
    req: &AuthorizeRequest,
    session: &Session,
    household: Option<HouseholdId>,
    scopes: &[String],
) -> Response {
    let grant = CodeGrant::new(
        req,
        session.account,
        household,
        scopes,
        session.id,
        session.auth_time,
    );
    match authorizer.issue_code(&grant).await {
        Ok(location) => to_client(&location),
        Err(error) => {
            tracing::error!(%error, "could not issue an authorization code");
            oauth_error(&req.error(
                authorizer.issuer(),
                "server_error",
                "the code could not be issued",
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_must_resume_an_authorization() {
        assert!(valid_next("/oauth/authorize?client_id=x").is_some());
        assert!(valid_next("/").is_none());
        assert!(valid_next("//evil.example/oauth/authorize?").is_none());
        assert!(valid_next("https://evil.example/oauth/authorize?").is_none());
        assert!(valid_next("/oauth/authorize?\\x").is_none());
    }

    #[test]
    fn form_action_names_origin_or_scheme() {
        let https = Url::parse("https://app.example:8443/cb").unwrap_or_else(|_| unreachable!());
        assert_eq!(form_action_source(&https), "https://app.example:8443");
        let private =
            Url::parse("dev.stube.app:/oauth/callback").unwrap_or_else(|_| unreachable!());
        assert_eq!(form_action_source(&private), "dev.stube.app:");
    }
}
