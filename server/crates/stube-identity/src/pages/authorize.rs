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
use stube_sdk::mcp::ConsentRequest;
use stube_sdk::principal::{Role, UPLOAD_SCOPE};
use stube_sdk::{AccountId, ClientId, HouseholdId};
use url::Url;

use super::texts::{self, Texts};
use super::{
    ModuleNames, Pages, csrf, message, message_in, message_with_link_in, rate_limited, unavailable,
};
use crate::accounts::Account;
use crate::authn::session::{Pending, Session};
use crate::oauth::authorize::{
    Approval, AuthorizeRequest, Authorizer, CORE_ADMIN, CodeGrant, ErrorRedirect, GrantResource,
    INSTANCE_ADMIN, Membership, Rejection,
};
use crate::oauth::clients::ClientKind;

/// The CSRF form ID of the authorization page.
const FORM: &str = "authorize";

/// Where sign-in may return to: a resumed authorization request, an
/// invitation page, a device's code or the account's own sign-in methods.
#[must_use]
pub(super) fn valid_next(next: &str) -> Option<&str> {
    let authorize = next.starts_with("/oauth/authorize?")
        && !next.contains(|c: char| c == '\\' || c.is_control());
    // An invitation link: a bare token of base64url characters only.
    let invite = next.strip_prefix("/invite/").is_some_and(|token| {
        !token.is_empty()
            && token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    });
    (authorize || invite || super::device::valid_next(next) || next == "/account/security")
        .then_some(next)
}

/// The reason from the protocol is English, so its page is too.
fn error_page(detail: &str) -> Response {
    message(StatusCode::BAD_REQUEST, "Authorization failed", detail)
}

/// A refusal of the form, in the reader's language.
fn refused_form(detail: fn(&Texts) -> &'static str) -> Response {
    let t = texts::current();
    let refused = (t.consent.failed, detail(t));
    message_in(t, StatusCode::BAD_REQUEST, refused)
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

/// The sign-in page, returning to the authorization request in `query` afterwards.
fn sign_in_then_resume(authorizer: &Authorizer, query: &str) -> String {
    let next = format!("/oauth/authorize?{}", authorizer.mark_sign_in(query));
    let next: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("next", &next)
        .finish();
    format!("/login?{next}")
}

/// The answer to a request whose sign-in is missing or too old.
fn sign_in_first(authorizer: &Authorizer, req: &AuthorizeRequest, query: &str) -> Response {
    if req.prompt.none {
        return oauth_error(&req.error(
            authorizer.issuer(),
            "login_required",
            "the person must sign in",
        ));
    }
    Redirect::to(&sign_in_then_resume(authorizer, query)).into_response()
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
                && now - session.auth_time <= req.resume_limit();
            (!stale || resumed).then_some((session, resumed))
        }
        None => None,
    };
    let Some((session, resumed)) = session else {
        return sign_in_first(&authorizer, &req, &query);
    };
    proceed(&pages, &authorizer, &req, &session, (&query, resumed)).await
}

/// The account of `session` and the households a grant may be bound to,
/// or the response refusing the request.
async fn subject(
    pages: &Pages,
    authorizer: &Authorizer,
    req: &AuthorizeRequest,
    session: &Session,
    interactive_return: bool,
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
        if interactive_return {
            let t = texts::current();
            let refusal = &t.household_refusal;
            let location = req
                .error(
                    authorizer.issuer(),
                    "access_denied",
                    "the account is not a member of an active household",
                )
                .location();
            return Err(message_with_link_in(
                t,
                StatusCode::FORBIDDEN,
                (refusal.title, refusal.detail),
                (refusal.return_to_app, location),
            ));
        }
        return denied("the account is not a member of an active household");
    }
    Ok((account, memberships))
}

async fn proceed(
    pages: &Pages,
    authorizer: &Authorizer,
    req: &AuthorizeRequest,
    session: &Session,
    (query, resumed): (&str, bool),
) -> Response {
    let returned_from_sign_in = Authorizer::has_sign_in_marker(query);
    let (account, memberships) = match subject(
        pages,
        authorizer,
        req,
        session,
        returned_from_sign_in && !req.prompt.none,
    )
    .await
    {
        Ok(subject) => subject,
        Err(refused) => return refused,
    };
    // Every household on offer signed the person out since this sign-in.
    if !req.instance_admin() && !memberships.iter().any(|m| m.accepts(session.auth_time)) {
        return sign_in_first(authorizer, req, query);
    }
    let first_party = req.client.kind == ClientKind::FirstParty;
    // A third-party client within an existing grant needs no page, unless the
    // request returned from interactive sign-in: the sign-in form's
    // `form-action 'self'` would block a 303 to the client, so the Allow page
    // (with its widened `form-action`) must show first. Presence of the parsed
    // marker is enough for that; validity is checked separately for freshness
    // and trust, and `prompt=none` still answers silently. Grants say nothing
    // about `/mcp`, whose approval the MCP consent extension records
    // (design.md §6), so an `/mcp` request always asks.
    if (!returned_from_sign_in || req.prompt.none)
        && !first_party
        && !req.prompt.consent
        && req.resource == authorizer.api_resource()
        && let [membership] = memberships.as_slice()
    {
        let scopes = req.scopes_for(Some(membership.role));
        match authorizer
            .granted(
                account.id,
                &req.client.id,
                membership.household,
                GrantResource::Api,
            )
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
    // For `/mcp` every extension is asked about each household the person may
    // choose. The answer only says whether an approval is current: the page is
    // shown either way, and a failing extension counts as needing consent.
    let approved = mcp_approvals_current(authorizer, req, account.id, &memberships).await;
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
    let Some(id) = super::pending_id() else {
        return unavailable();
    };
    let clean = authorizer.without_marker(query);
    // The scopes the page names; an answer that would issue more shows
    // the page again.
    let shown = issuable_scopes(req, &memberships);
    let pending = json!({ "query": clean, "shown": shown, "resumed": resumed });
    if let Err(error) = pages.0.sessions.put_pending(session.id, &id, pending).await {
        tracing::error!(%error, "could not keep the authorization request");
        return unavailable();
    }
    let consent = consent_blocks(authorizer, req, &account, &memberships, &approved);
    let names = &pages.0.config.module_names;
    authorization_page(req, &account, &memberships, session, &id, (consent, names))
}

/// What one consent extension section shows.
struct SectionView {
    title: String,
    items: Vec<ItemView>,
    choices: Vec<ChoiceView>,
}

struct ItemView {
    label: String,
    detail: String,
    destructive: bool,
    translated: bool,
}

struct ChoiceView {
    /// The form field the answer comes back in.
    field: String,
    label: String,
    checked: bool,
}

/// The `/mcp` sections for one household the person may pick.
struct ConsentBlock {
    household: String,
    /// Whether an earlier approval is still current, so this renews it.
    renewal: bool,
    sections: Vec<SectionView>,
}

/// The households among `memberships` where the person's earlier `/mcp` consent still
/// stands: an extension applies, none needs consent, and the grant they gave this client
/// for `/mcp` covers the scopes now requested. Every extension is asked for every household
/// either way; empty for any other resource.
async fn mcp_approvals_current(
    authorizer: &Authorizer,
    req: &AuthorizeRequest,
    account: AccountId,
    memberships: &[Membership],
) -> std::collections::BTreeSet<HouseholdId> {
    let mut current = std::collections::BTreeSet::new();
    if req.resource != authorizer.mcp_resource() {
        return current;
    }
    let client = ClientId::new(req.client.id.clone());
    for membership in memberships {
        let needs = authorizer
            .consent()
            .mcp_needs_consent(account, &client, membership.household)
            .await;
        if needs || !authorizer.consent().has_mcp() {
            continue;
        }
        let scopes = req.scopes_for(Some(membership.role));
        let covered = authorizer
            .granted(
                account,
                &req.client.id,
                membership.household,
                GrantResource::Mcp,
            )
            .await
            .ok()
            .flatten()
            .is_some_and(|granted| scopes.iter().all(|scope| granted.contains(scope)));
        if covered {
            current.insert(membership.household);
        }
    }
    current
}

/// The form field of the choice `id` offered for `household`.
fn choice_field(household: HouseholdId, id: &str) -> String {
    format!("choice.{household}.{id}")
}

/// The sections of the consent extensions for a request to `/mcp`, one block
/// per household the person may choose, so the page names every tool that the
/// chosen household's scopes would expose. Empty for any other resource.
fn consent_blocks(
    authorizer: &Authorizer,
    req: &AuthorizeRequest,
    account: &Account,
    memberships: &[Membership],
    approved: &std::collections::BTreeSet<HouseholdId>,
) -> Vec<ConsentBlock> {
    if req.resource != authorizer.mcp_resource() {
        return Vec::new();
    }
    let client = ClientId::new(req.client.id.clone());
    memberships
        .iter()
        .map(|membership| {
            let scopes = req.scopes_for(Some(membership.role));
            let consent = ConsentRequest::new(
                "/mcp",
                membership.household,
                account.id,
                &client,
                &scopes,
                membership.role,
            )
            .in_language(texts::current().tag);
            let sections = authorizer
                .consent()
                .mcp_sections(&consent)
                .into_iter()
                .map(|section| SectionView {
                    title: section.title,
                    items: section
                        .items
                        .into_iter()
                        .map(|item| ItemView {
                            label: item.label,
                            detail: item.detail,
                            destructive: item.destructive,
                            translated: item.translated,
                        })
                        .collect(),
                    choices: section
                        .choices
                        .into_iter()
                        .map(|choice| ChoiceView {
                            field: choice_field(membership.household, &choice.id),
                            label: choice.label,
                            checked: choice.default,
                        })
                        .collect(),
                })
                .collect();
            ConsentBlock {
                household: membership.name.clone(),
                renewal: approved.contains(&membership.household),
                sections,
            }
        })
        .collect()
}

pub(super) struct HouseholdChoice {
    pub(super) id: String,
    pub(super) name: String,
}

#[derive(Template)]
#[template(path = "authorize.html")]
struct AuthorizePage {
    t: &'static Texts,
    heading: String,
    first_party: bool,
    client_name: String,
    redirect_host: String,
    unverified: bool,
    display_name: String,
    username: String,
    scopes: Vec<ScopeGroup>,
    admin_notes: Vec<&'static str>,
    households: Vec<HouseholdChoice>,
    csrf: String,
    request: String,
    consent: Vec<ConsentBlock>,
}

/// Lines of the page under the heading that says what they allow.
struct ScopeGroup {
    title: &'static str,
    lines: Vec<String>,
}

/// The index of the heading for `scope`, most far-reaching first: writing also deletes, so the first
/// says both. An unknown one counts as the most.
fn group_of(scope: &str) -> usize {
    match scope {
        "openid" | "offline_access" => 2,
        "profile" | "email" => 1,
        _ => usize::from(scope.ends_with(":read")),
    }
}

/// What the person is told `scopes` grant: one line per scope, but one per area for
/// `<area>:read` and `<area>:write`. A write scope is said to see as well, because `/mcp`
/// lets it read.
fn describe(t: &Texts, names: &ModuleNames, scopes: &[String]) -> Vec<ScopeGroup> {
    let c = &t.consent;
    let mut lines: Vec<(usize, String)> = Vec::new();
    for scope in scopes {
        let line = match (scope.as_str(), scope.rsplit_once(':')) {
            ("openid", _) => c.who_you_are.to_owned(),
            ("profile", _) => c.name_and_username.to_owned(),
            ("email", _) => c.email.to_owned(),
            ("offline_access", _) => c.stay_signed_in.to_owned(),
            // The line of `core:write` says it already.
            (UPLOAD_SCOPE, _) if scopes.iter().any(|s| s == "core:write") => continue,
            (UPLOAD_SCOPE, _) => c.upload.to_owned(),
            (CORE_ADMIN, _) => c.administer_household.to_owned(),
            (INSTANCE_ADMIN, _) => c.administer_stube.to_owned(),
            (_, Some((area, "read" | "write"))) => {
                let writes = scopes.iter().any(|s| {
                    s.strip_suffix(":write")
                        .is_some_and(|written| written == area)
                });
                // A read scope beside its write scope is the write line again.
                let group = usize::from(!writes);
                // English says the module's id, as the scope does.
                let line = if area == stube_sdk::CORE_ID {
                    (c.see_core)(writes).to_owned()
                } else {
                    let name = names.get(area).and_then(|n| n.get(t.lang));
                    (c.see)(name.map_or(area, String::as_str), writes)
                };
                if !lines.iter().any(|(_, said)| *said == line) {
                    lines.push((group, line));
                }
                continue;
            }
            (other, _) => other.to_owned(),
        };
        if !lines.iter().any(|(_, said)| *said == line) {
            lines.push((group_of(scope), line));
        }
    }
    c.groups
        .into_iter()
        .enumerate()
        .filter_map(|(group, title)| {
            let lines: Vec<String> = lines
                .iter()
                .filter(|(of, _)| *of == group)
                .map(|(_, line)| line.clone())
                .collect();
            (!lines.is_empty()).then_some(ScopeGroup { title, lines })
        })
        .collect()
}

fn is_admin(role: Role) -> bool {
    matches!(role, Role::Owner | Role::Admin)
}

/// The scopes the page lists: `core:admin` only when one of the households
/// could receive it.
fn shown_scopes(req: &AuthorizeRequest, memberships: &[Membership]) -> Vec<String> {
    if memberships.iter().any(|m| is_admin(m.role)) {
        req.scopes.clone()
    } else {
        req.scopes_for(None)
    }
}

/// The scopes each offered household would get as the page is shown,
/// keyed by household ID (`""` for an `instance:admin` request).
fn issuable_scopes(
    req: &AuthorizeRequest,
    memberships: &[Membership],
) -> std::collections::BTreeMap<String, Vec<String>> {
    if req.instance_admin() {
        return [(String::new(), req.scopes.clone())].into();
    }
    memberships
        .iter()
        .map(|m| (m.household.to_string(), req.scopes_for(Some(m.role))))
        .collect()
}

fn authorization_page(
    req: &AuthorizeRequest,
    account: &Account,
    memberships: &[Membership],
    session: &Session,
    id: &str,
    (consent, names): (Vec<ConsentBlock>, &ModuleNames),
) -> Response {
    let t = texts::current();
    let first_party = req.client.kind == ClientKind::FirstParty;
    let redirect = Url::parse(&req.redirect_uri).ok();
    let mut admin_notes = Vec::new();
    if req.instance_admin() {
        admin_notes.push(t.consent.instance_admin_note);
    }
    if req.scopes.iter().any(|s| s == CORE_ADMIN) {
        if memberships.iter().all(|m| is_admin(m.role)) {
            admin_notes.push(t.consent.household_admin_note);
        } else if memberships.iter().any(|m| is_admin(m.role)) {
            admin_notes.push(t.consent.some_households_admin_note);
        }
    }
    let page = AuthorizePage {
        t,
        heading: (t.proceed.heading)(&account.display_name),
        first_party,
        client_name: req.client.name.clone(),
        redirect_host: redirect
            .as_ref()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_else(|| req.redirect_uri.clone()),
        unverified: matches!(req.client.kind, ClientKind::Dynamic | ClientKind::Cimd),
        display_name: account.display_name.clone(),
        username: account.username.clone(),
        scopes: describe(t, names, &shown_scopes(req, memberships)),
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
        consent,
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
    /// The choices the consent extensions offered, by `choice.<household>.<id>`.
    #[serde(flatten)]
    extra: std::collections::BTreeMap<String, String>,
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
    let headers = request.headers().clone();
    let Ok(Form(form)) = Form::<DecisionForm>::from_request(request, &()).await else {
        return refused_form(|t| t.consent.incomplete);
    };
    if !csrf::verify(session.csrf_secret(), FORM, &form.csrf) {
        let t = texts::current();
        return message_in(
            t,
            StatusCode::FORBIDDEN,
            (t.common.refused, t.common.expired_form),
        );
    }
    let pending = match take_pending(&pages, &session, &form.request).await {
        Ok(pending) => pending,
        Err(refused) => return refused,
    };
    let Some(query) = pending
        .value
        .get("query")
        .and_then(|q| q.as_str())
        .map(str::to_owned)
    else {
        return expired();
    };
    // A passing failure keeps the request for another try.
    let keep = async || {
        if let Err(error) = pages
            .0
            .sessions
            .restore_pending(session.id, &form.request, pending.clone())
            .await
        {
            tracing::error!(%error, "could not keep the authorization request");
        }
    };
    let req = match authorizer.validate(&query, ip).await {
        Ok(req) => req,
        Err(rejection) => {
            if matches!(
                rejection,
                Rejection::RateLimited(_) | Rejection::Unavailable(_)
            ) {
                keep().await;
            }
            return rejected(rejection);
        }
    };
    // Signs out and asks for a sign-in that resumes this very request, built from what the
    // server kept of it, never from the form.
    if form.decision == "switch" {
        let location = sign_in_then_resume(&authorizer, &query);
        return super::end_session(&pages, &headers, &location).await;
    }
    if form.decision != "allow" {
        return oauth_error(&req.error(
            authorizer.issuer(),
            "access_denied",
            "the person declined the request",
        ));
    }
    let shown: std::collections::BTreeMap<String, Vec<String>> = pending
        .value
        .get("shown")
        .and_then(|s| serde_json::from_value(s.clone()).ok())
        .unwrap_or_default();
    let answer = Answer {
        query: &query,
        household: form.household.as_deref(),
        posted: &form.extra,
        shown: &shown,
        resumed: pending
            .value
            .get("resumed")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
    };
    let (response, retry) = approve(&pages, &authorizer, &req, &session, &answer).await;
    if retry {
        keep().await;
    }
    response
}

/// What the person approved on the page.
struct Answer<'a> {
    /// The request's query.
    query: &'a str,
    /// The posted household, if any.
    household: Option<&'a str>,
    /// Every other posted field: the consent extensions' checked choices.
    posted: &'a std::collections::BTreeMap<String, String>,
    /// The scopes each offered household would get when the page was shown.
    shown: &'a std::collections::BTreeMap<String, Vec<String>>,
    /// Whether the session signed in for this request.
    resumed: bool,
}

/// Issues the code the person approved; `true` beside the answer when the
/// failure passes and the request should be kept for another try.
async fn approve(
    pages: &Pages,
    authorizer: &Authorizer,
    req: &AuthorizeRequest,
    session: &Session,
    answer: &Answer<'_>,
) -> (Response, bool) {
    // Too long since the sign-in for `max_age`: start the request again,
    // which signs the person in first.
    let restart = || {
        (
            Redirect::to(&format!("/oauth/authorize?{}", answer.query)).into_response(),
            false,
        )
    };
    if req
        .answer_limit(answer.resumed)
        .is_some_and(|limit| pages.0.clock.now() - session.auth_time > limit)
    {
        return restart();
    }
    let memberships = match subject(pages, authorizer, req, session, false).await {
        Ok((_, memberships)) => memberships,
        Err(refused) => {
            let retry = refused.status() == StatusCode::SERVICE_UNAVAILABLE;
            return (refused, retry);
        }
    };
    if req.instance_admin() {
        return (
            issue(authorizer, req, session, None, &req.scopes).await,
            false,
        );
    }
    // A posted household must still be one of the person's; only a form
    // without one falls back to the sole membership.
    let chosen = match answer.household {
        Some(posted) => posted
            .parse::<HouseholdId>()
            .ok()
            .and_then(|h| memberships.iter().find(|m| m.household == h)),
        None => match memberships.as_slice() {
            [only] => Some(only),
            _ => None,
        },
    };
    let Some(membership) = chosen else {
        let error = req.error(
            authorizer.issuer(),
            "access_denied",
            "no household of the account was chosen",
        );
        return (oauth_error(&error), false);
    };
    if !membership.accepts(session.auth_time) {
        return (sign_in_first(authorizer, req, answer.query), false);
    }
    let scopes = req.scopes_for(Some(membership.role));
    // A role gained since the page was shown would issue a scope the page
    // did not name: show it again.
    let shown = answer
        .shown
        .get(&membership.household.to_string())
        .map(Vec::as_slice)
        .unwrap_or_default();
    if !scopes.iter().all(|s| shown.contains(s)) {
        return restart();
    }
    let choices = answered_choices(
        authorizer,
        req,
        session.account,
        membership,
        &scopes,
        answer.posted,
    );
    let approval = Approval {
        request: req,
        account: session.account,
        household: membership.household,
        role: membership.role,
        scopes: &scopes,
        choices: &choices,
    };
    // The grant and the extensions' approvals are stored together or not at
    // all; a first-party client has no consent grant but `/mcp` still needs
    // its approval.
    if (req.client.kind != ClientKind::FirstParty || req.resource == authorizer.mcp_resource())
        && let Err(error) = authorizer.record_consent(&approval).await
    {
        tracing::error!(%error, "could not record a consent grant");
        let error = req.error(
            authorizer.issuer(),
            "server_error",
            "the grant could not be recorded",
        );
        return (oauth_error(&error), false);
    }
    let household = Some(membership.household);
    (
        issue(authorizer, req, session, household, &scopes).await,
        false,
    )
}

/// The choices the person checked among those the consent extensions offered
/// for `membership`'s household; an offered choice that was not posted is off.
fn answered_choices(
    authorizer: &Authorizer,
    req: &AuthorizeRequest,
    account: AccountId,
    membership: &Membership,
    scopes: &[String],
    posted: &std::collections::BTreeMap<String, String>,
) -> std::collections::BTreeMap<String, bool> {
    if req.resource != authorizer.mcp_resource() {
        return std::collections::BTreeMap::new();
    }
    let client = ClientId::new(req.client.id.clone());
    let consent = ConsentRequest::new(
        "/mcp",
        membership.household,
        account,
        &client,
        scopes,
        membership.role,
    );
    authorizer
        .consent()
        .mcp_sections(&consent)
        .into_iter()
        .flat_map(|section| section.choices)
        .map(|choice| {
            let checked = posted.contains_key(&choice_field(membership.household, &choice.id));
            (choice.id, checked)
        })
        .collect()
}

fn expired() -> Response {
    refused_form(|t| t.consent.expired)
}

/// Removes and returns the pending request `id`, or the answer when it is
/// gone.
async fn take_pending(pages: &Pages, session: &Session, id: &str) -> Result<Pending, Response> {
    match pages.0.sessions.take_pending(session.id, id).await {
        Ok(Some(pending)) => Ok(pending),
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
        &session.amr,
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
    use axum::http::HeaderMap;

    use super::*;
    use crate::accounts::Language;

    async fn said(language: Language, scopes: &[&str]) -> Vec<String> {
        let scopes: Vec<String> = scopes.iter().map(|&s| s.to_owned()).collect();
        let groups = async { describe(texts::current(), &ModuleNames::new(), &scopes) };
        texts::answer_in(language, &HeaderMap::new(), groups)
            .await
            .into_iter()
            .flat_map(|group| group.lines)
            .collect()
    }

    #[tokio::test]
    async fn the_consent_page_says_what_uploading_allows() {
        for (language, line) in [
            (Language::English, "Upload content to your household"),
            (Language::German, "Inhalte in den Haushalt hochladen"),
        ] {
            assert_eq!(said(language, &["core:upload"]).await, [line]);
            assert_eq!(
                said(language, &["core:write", "core:upload"]).await,
                said(language, &["core:write"]).await
            );
        }
    }

    #[test]
    fn next_is_an_authorization_or_invitation() {
        assert!(valid_next("/oauth/authorize?client_id=x").is_some());
        assert!(valid_next("/account/security").is_some());
        assert!(valid_next("/account/security/x").is_none());
        assert!(valid_next("/").is_none());
        assert!(valid_next("//evil.example/oauth/authorize?").is_none());
        assert!(valid_next("https://evil.example/oauth/authorize?").is_none());
        assert!(valid_next("/oauth/authorize?\\x").is_none());
        assert!(valid_next("/device").is_some());
        assert!(valid_next("/device?user_code=WDJB-MJHT").is_some());
        assert!(valid_next("/device?user_code=WDJB-MJHT&next=//evil").is_none());
        assert!(valid_next("/device?user_code=").is_none());
        assert!(valid_next("/device/decision").is_none());
        assert!(valid_next("/invite/AbC-_9").is_some());
        assert!(valid_next("/invite/").is_none());
        assert!(valid_next("/invite/x/../../evil").is_none());
        assert!(valid_next("/invite/x?next=//evil").is_none());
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
