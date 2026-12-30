//! The authorization endpoint's rules (the `oidc-provider` spec): request
//! validation, household selection, consent grants and authorization codes.
//! The pages in `pages::authorize` drive the browser through them.
//!
//! Validation runs in two steps. Until the client and its `redirect_uri` are
//! known to belong together, every failure renders an error page
//! ([`Rejection::Page`]); afterwards failures are sent to the client as an
//! OAuth error redirect carrying `state` and `iss` (RFC 9207).

use std::collections::BTreeSet;
use std::net::IpAddr;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use stube_db::{Db, DbError};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::mcp::ConsentRequest;
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::{TxScope, TxSource};
use stube_sdk::sealer::Sealer;
use stube_sdk::{AccountId, ClientId, HouseholdId, HouseholdTx, Principal, SessionId};
use time::{Duration, OffsetDateTime};
use url::Url;

use crate::authn::session::Amr;
use crate::authn::throttle::RateLimited;
use crate::clock::Clock;
use crate::crypto::{OpaqueKind, OpaqueToken};
use crate::oauth::cimd::{Cimd, CimdError};
use crate::oauth::clients::{
    APP_CLIENT_ID, Client, ClientKind, Clients, GRANT_AUTHORIZATION_CODE, WEB_CLIENT_ID,
};
use crate::oauth::consent::{ConsentExtensions, MCP_RESOURCE};
use crate::oauth::metadata::issuer;
use crate::oauth::scopes;

/// How long an authorization code is valid.
pub const CODE_LIFETIME: Duration = Duration::seconds(60);
/// Longest accepted `nonce` and `state`, in bytes.
const MAX_ECHOED: usize = 1024;

/// The scopes an `instance:admin` request may carry besides it.
const OPENID_SCOPES: &[&str] = &["openid", "profile", "email", "offline_access"];
/// The parameters an authorization response adds to the redirect.
const RESPONSE_PARAMS: &[&str] = &[
    "code",
    "state",
    "iss",
    "error",
    "error_description",
    "error_uri",
];
pub use crate::oauth::scopes::{CORE_ADMIN, INSTANCE_ADMIN};

/// The `prompt` values of a request.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Prompt {
    /// `none`: no user interaction.
    pub none: bool,
    /// `login`: authenticate again.
    pub login: bool,
    /// `consent`: ask for consent even when a grant covers the request.
    pub consent: bool,
}

/// A validated authorization request.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct AuthorizeRequest {
    /// The client.
    pub client: Client,
    /// The redirect URI, exactly as requested.
    pub redirect_uri: String,
    /// The client's `state`, echoed back.
    pub state: Option<String>,
    /// The S256 PKCE challenge.
    pub code_challenge: String,
    /// The resource (`<public_url>/api` or `/mcp`).
    pub resource: String,
    /// The requested scopes, without duplicates.
    pub scopes: Vec<String>,
    /// The `OpenID` Connect nonce.
    pub nonce: Option<String>,
    /// The `household` parameter.
    pub household: Option<HouseholdId>,
    /// `prompt`.
    pub prompt: Prompt,
    /// `max_age` in seconds.
    pub max_age: Option<i64>,
}

impl AuthorizeRequest {
    /// How old a sign-in may be when the person answers the page; `None`
    /// without `max_age`. A sign-in made for this request (`resumed`) gets
    /// at least [`INTERACTION_FLOOR`]; an earlier session only `max_age`.
    #[must_use]
    pub fn answer_limit(&self, resumed: bool) -> Option<Duration> {
        self.max_age.map(|max| {
            let max = Duration::seconds(max);
            if resumed {
                max.max(INTERACTION_FLOOR)
            } else {
                max
            }
        })
    }

    /// How old the sign-in made for this request (after the sign-in
    /// marker) may be when the request resumes.
    #[must_use]
    pub fn resume_limit(&self) -> Duration {
        self.answer_limit(true)
            .map_or(RESUME_SIGN_IN_GRACE, |limit| {
                limit.min(RESUME_SIGN_IN_GRACE)
            })
    }

    /// Whether the request asks for instance administration (and binds no
    /// household).
    #[must_use]
    pub fn instance_admin(&self) -> bool {
        self.scopes.iter().any(|s| s == INSTANCE_ADMIN)
    }

    /// The OAuth error redirect for this request.
    #[must_use]
    pub fn error(&self, issuer: &str, error: &'static str, description: &str) -> ErrorRedirect {
        ErrorRedirect {
            redirect_uri: self.redirect_uri.clone(),
            state: self.state.clone(),
            issuer: issuer.to_owned(),
            error,
            description: description.to_owned(),
        }
    }

    /// The scopes issued to a member with `role`: `core:admin` only for
    /// owners and admins.
    #[must_use]
    pub fn scopes_for(&self, role: Option<Role>) -> Vec<String> {
        scopes::for_role(self.scopes.clone(), role)
    }
}

/// An OAuth error sent to the client's redirect URI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorRedirect {
    redirect_uri: String,
    state: Option<String>,
    issuer: String,
    /// The OAuth error code.
    pub error: &'static str,
    /// A description for the client's developer.
    pub description: String,
}

impl ErrorRedirect {
    /// The redirect's `Location`.
    #[must_use]
    pub fn location(&self) -> String {
        redirect_location(
            &self.redirect_uri,
            &[
                ("error", self.error),
                ("error_description", &self.description),
            ],
            self.state.as_deref(),
            &self.issuer,
        )
    }
}

/// `redirect_uri` with `params`, `state` and `iss` added to its query.
fn redirect_location(
    redirect_uri: &str,
    params: &[(&str, &str)],
    state: Option<&str>,
    issuer: &str,
) -> String {
    let Ok(mut url) = Url::parse(redirect_uri) else {
        // Registered redirects are absolute URLs; unreachable in practice.
        return redirect_uri.to_owned();
    };
    {
        let mut query = url.query_pairs_mut();
        for (name, value) in params {
            query.append_pair(name, value);
        }
        if let Some(state) = state {
            query.append_pair("state", state);
        }
        query.append_pair("iss", issuer);
    }
    url.into()
}

/// Why a request cannot proceed.
#[derive(Debug)]
#[non_exhaustive]
pub enum Rejection {
    /// The client or its redirect is unknown or unusable: render an error
    /// page and never redirect.
    Page(String),
    /// Send the client an OAuth error.
    Redirect(ErrorRedirect),
    /// Too many client metadata document fetches from this IP.
    RateLimited(RateLimited),
    /// A service failed (logged by the caller).
    Unavailable(String),
}

/// A household the account may bind a grant to.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Membership {
    /// The household.
    pub household: HouseholdId,
    /// Its name.
    pub name: String,
    /// The account's role in it.
    pub role: Role,
    /// When the household signed the account out, if it did.
    pub(crate) signed_out_at: Option<OffsetDateTime>,
}

impl Membership {
    /// Whether the household still accepts a sign-in at `auth_time`.
    pub(crate) fn accepts(&self, auth_time: OffsetDateTime) -> bool {
        crate::sign_out::accepts(self.signed_out_at, Some(auth_time))
    }
}

/// What an authorization code is issued for.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CodeGrant<'a> {
    /// The request.
    pub request: &'a AuthorizeRequest,
    /// The account.
    pub account: AccountId,
    /// The bound household; `None` only for `instance:admin`.
    pub household: Option<HouseholdId>,
    /// The issued scopes.
    pub scopes: &'a [String],
    /// The browser session.
    pub session: SessionId,
    /// When the account last authenticated.
    pub auth_time: OffsetDateTime,
    /// How it authenticated.
    pub amr: &'a [Amr],
}

impl<'a> CodeGrant<'a> {
    /// A code for `request` on behalf of `account`.
    #[must_use]
    pub fn new(
        request: &'a AuthorizeRequest,
        account: AccountId,
        household: Option<HouseholdId>,
        scopes: &'a [String],
        session: SessionId,
        auth_time: OffsetDateTime,
        amr: &'a [Amr],
    ) -> Self {
        Self {
            request,
            account,
            household,
            scopes,
            session,
            auth_time,
            amr,
        }
    }
}

/// The audience a consent grant was given for. A grant for one never authorizes the
/// other; rows from before the audience was recorded are neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum GrantResource {
    /// `<public_url>/api`.
    Api,
    /// `<public_url>/mcp`.
    Mcp,
}

impl GrantResource {
    /// The value stored in `core.consent_grants.resource`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Api => "api",
            Self::Mcp => "mcp",
        }
    }
}

/// What the person approved on the page, to record in one transaction.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Approval<'a> {
    /// The request that was approved.
    pub request: &'a AuthorizeRequest,
    /// The person.
    pub account: AccountId,
    /// The household the grant binds.
    pub household: HouseholdId,
    /// The person's role there.
    pub role: Role,
    /// The scopes issued.
    pub scopes: &'a [String],
    /// The choices the extensions' sections offered, as answered.
    pub choices: &'a std::collections::BTreeMap<String, bool>,
}

/// An authorization service operation failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AuthorizeError {
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
    /// The household transaction could not begin or commit.
    #[error("household transaction failed: {0}")]
    Household(String),
    /// No random code could be drawn.
    #[error(transparent)]
    Random(#[from] crate::crypto::RandomError),
    /// The household's enabled modules could not be read.
    #[error("household modules could not be read: {0:?}")]
    Modules(stube_sdk::Problem),
    /// A consent extension refused to record the grant.
    #[error("a consent extension failed: {0:?}")]
    Consent(stube_sdk::Problem),
}

impl From<sqlx::Error> for AuthorizeError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

/// `Sealer` purpose of the sign-in marker of a resumed request.
const RESUME_PURPOSE: &str = "identity/authorize-resume/v1";
/// The query parameter that carries the marker.
pub const RESUME_PARAM: &str = "stube_login";
/// How long after it was set a marker counts.
const RESUME_LIFETIME: Duration = Duration::minutes(10);
/// How recent the sign-in of a resumed request must be: the marker stands
/// for the sign-in the person was just sent to, not a later reload.
pub const RESUME_SIGN_IN_GRACE: Duration = Duration::minutes(2);
/// The least time a person gets between signing in and confirming, whatever
/// `max_age` says; a shorter limit could never be met and would send them
/// back to sign in forever. The issued `auth_time` tells the client.
pub const INTERACTION_FLOOR: Duration = Duration::minutes(1);

/// The authorization service.
#[derive(Clone)]
pub struct Authorizer {
    db: Db,
    clients: Clients,
    cimd: Cimd,
    tx: std::sync::Arc<dyn TxSource>,
    public_url: Url,
    issuer: String,
    modules: BTreeSet<String>,
    household_modules: Option<std::sync::Arc<dyn HouseholdModules>>,
    sealer: std::sync::Arc<dyn Sealer>,
    clock: std::sync::Arc<dyn Clock>,
    consent: ConsentExtensions,
}

impl std::fmt::Debug for Authorizer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Authorizer")
            .field("issuer", &self.issuer)
            .finish_non_exhaustive()
    }
}

/// The services and settings of an [`Authorizer`].
#[derive(Clone)]
#[non_exhaustive]
pub struct AuthorizerParts {
    /// The database.
    pub db: Db,
    /// The client registry.
    pub clients: Clients,
    /// The document client resolver.
    pub cimd: Cimd,
    /// Household transactions on the core tables (consent grants).
    pub tx: std::sync::Arc<dyn TxSource>,
    /// `server.public_url`.
    pub public_url: Url,
    /// The enabled modules, whose `<id>:read` and `<id>:write` scopes are
    /// known.
    pub modules: BTreeSet<String>,
    /// The modules each household has on; `stube-web` codes leave out the
    /// scopes of the others. `None` treats every module in `modules` as on.
    pub household_modules: Option<std::sync::Arc<dyn HouseholdModules>>,
    /// Signs the sign-in marker of resumed requests.
    pub sealer: std::sync::Arc<dyn Sealer>,
    /// The time source.
    pub clock: std::sync::Arc<dyn Clock>,
    /// The consent extensions of `/mcp`, filled in by the binary.
    pub consent: ConsentExtensions,
}

impl std::fmt::Debug for AuthorizerParts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthorizerParts")
            .field("public_url", &self.public_url.as_str())
            .finish_non_exhaustive()
    }
}

impl AuthorizerParts {
    /// The parts of an authorizer for `public_url` with no module enabled.
    #[must_use]
    pub fn new(
        db: Db,
        clients: Clients,
        cimd: Cimd,
        tx: std::sync::Arc<dyn TxSource>,
        public_url: Url,
        sealer: std::sync::Arc<dyn Sealer>,
        clock: std::sync::Arc<dyn Clock>,
    ) -> Self {
        Self {
            db,
            clients,
            cimd,
            tx,
            public_url,
            modules: BTreeSet::new(),
            household_modules: None,
            sealer,
            clock,
            consent: ConsentExtensions::default(),
        }
    }
}

/// A query string's parameters, with repeated names noted.
struct Params {
    pairs: Vec<(String, String)>,
}

impl Params {
    fn parse(query: &str) -> Self {
        Self {
            pairs: url::form_urlencoded::parse(query.as_bytes())
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .filter(|(k, _)| k != RESUME_PARAM)
                .collect(),
        }
    }

    /// The value of `name`; `Err` when it is repeated (RFC 6749 §3.1).
    fn get(&self, name: &str) -> Result<Option<&str>, ()> {
        let mut values = self.pairs.iter().filter(|(k, _)| k == name);
        let first = values.next().map(|(_, v)| v.as_str());
        if values.next().is_some() {
            return Err(());
        }
        Ok(first.filter(|v| !v.is_empty()))
    }

    /// The parameters without the sign-in marker, re-encoded.
    fn canonical(&self) -> String {
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in &self.pairs {
            query.append_pair(k, v);
        }
        query.finish()
    }

    fn has_repeats(&self) -> bool {
        let mut seen = BTreeSet::new();
        self.pairs.iter().any(|(k, _)| !seen.insert(k.as_str()))
    }
}

impl Authorizer {
    /// An authorizer over `parts`.
    #[must_use]
    pub fn new(parts: AuthorizerParts) -> Self {
        Self {
            issuer: issuer(&parts.public_url),
            db: parts.db,
            clients: parts.clients,
            cimd: parts.cimd,
            tx: parts.tx,
            public_url: parts.public_url,
            modules: parts.modules,
            household_modules: parts.household_modules,
            sealer: parts.sealer,
            clock: parts.clock,
            consent: parts.consent,
        }
    }

    /// The consent extensions of `/mcp`.
    #[must_use]
    pub fn consent(&self) -> &ConsentExtensions {
        &self.consent
    }

    /// The `/api` resource.
    #[must_use]
    pub fn api_resource(&self) -> String {
        format!("{}/api", self.issuer)
    }

    /// The issuer, for `iss` in responses.
    #[must_use]
    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// The client registry.
    #[must_use]
    pub fn clients(&self) -> &Clients {
        &self.clients
    }

    /// Validates the authorization request in `query`, from a browser at
    /// `ip` (counted when a client metadata document is fetched).
    ///
    /// # Errors
    ///
    /// [`Rejection`].
    pub async fn validate(&self, query: &str, ip: IpAddr) -> Result<AuthorizeRequest, Rejection> {
        let params = Params::parse(query);
        let page = |detail: &str| Rejection::Page(detail.to_owned());
        let client_id = params
            .get("client_id")
            .map_err(|()| page("The request names more than one client."))?
            .ok_or_else(|| page("The request does not name a client."))?;
        let client = self.client(client_id, ip).await?;
        let redirect_uri = params
            .get("redirect_uri")
            .map_err(|()| page("The request has more than one redirect address."))?
            .ok_or_else(|| page("The request has no redirect address."))?;
        if client.kind == ClientKind::Service || !client.redirect_matches(redirect_uri) {
            return Err(page(
                "The redirect address is not registered for this application.",
            ));
        }
        // The response's own parameters must not collide with the
        // redirect's query.
        if Url::parse(redirect_uri).is_ok_and(|url| {
            url.query_pairs()
                .any(|(k, _)| RESPONSE_PARAMS.contains(&k.as_ref()))
        }) {
            return Err(page(
                "The redirect address uses parameter names the response needs.",
            ));
        }
        let state = params
            .pairs
            .iter()
            .find(|(k, _)| k == "state")
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty());
        let request = AuthorizeRequest {
            client,
            redirect_uri: redirect_uri.to_owned(),
            state,
            code_challenge: String::new(),
            resource: String::new(),
            scopes: Vec::new(),
            nonce: None,
            household: None,
            prompt: Prompt::default(),
            max_age: None,
        };
        self.validate_rest(&params, request)
            .map_err(|(request, error, description)| {
                Rejection::Redirect(request.error(&self.issuer, error, description))
            })
    }

    async fn client(&self, client_id: &str, ip: IpAddr) -> Result<Client, Rejection> {
        let unknown = || Rejection::Page("This application is not registered here.".into());
        if client_id.starts_with("https://") {
            return match self.cimd.resolve(client_id, ip).await {
                Ok(client) => Ok(client),
                Err(CimdError::InvalidClient(reason)) => {
                    tracing::info!(%reason, "client metadata document refused");
                    Err(Rejection::Page(
                        "This application's description could not be verified.".into(),
                    ))
                }
                Err(CimdError::RateLimited(limited)) => Err(Rejection::RateLimited(limited)),
                Err(error) => Err(Rejection::Unavailable(error.to_string())),
            };
        }
        match self.clients.get(client_id).await {
            Ok(Some(client)) => Ok(client),
            Ok(None) => Err(unknown()),
            Err(error) => Err(Rejection::Unavailable(error.to_string())),
        }
    }

    /// The checks after the redirect is trusted; failures name the OAuth
    /// error to redirect with.
    #[expect(
        clippy::result_large_err,
        reason = "the request travels back so its redirect can carry the error"
    )]
    fn validate_rest(
        &self,
        params: &Params,
        mut request: AuthorizeRequest,
    ) -> Result<AuthorizeRequest, (AuthorizeRequest, &'static str, &'static str)> {
        macro_rules! fail {
            ($error:literal, $description:literal) => {
                return Err((request, $error, $description))
            };
        }
        // Checked first: every later error echoes `state`.
        if request.state.as_ref().is_some_and(|s| s.len() > MAX_ECHOED) {
            request.state = None;
            fail!("invalid_request", "state is too long");
        }
        if params.has_repeats() {
            fail!("invalid_request", "a parameter is repeated");
        }
        let get = |name| params.get(name).ok().flatten();
        if get("request").is_some() {
            fail!("request_not_supported", "request objects are not supported");
        }
        if get("request_uri").is_some() {
            fail!("request_uri_not_supported", "request_uri is not supported");
        }
        match get("response_type") {
            Some("code") => {}
            None => fail!("invalid_request", "response_type is missing"),
            Some(_) => fail!(
                "unsupported_response_type",
                "only response_type=code is supported"
            ),
        }
        if !request.client.may_use(GRANT_AUTHORIZATION_CODE) {
            fail!(
                "unauthorized_client",
                "the client may not use the authorization code grant"
            );
        }
        if get("code_challenge_method") != Some("S256") {
            fail!("invalid_request", "code_challenge_method must be S256");
        }
        match get("code_challenge") {
            Some(challenge) if is_s256_challenge(challenge) => {
                challenge.clone_into(&mut request.code_challenge);
            }
            _ => fail!(
                "invalid_request",
                "code_challenge must be a base64url SHA-256 hash"
            ),
        }
        let api = format!("{}/api", self.issuer);
        let mcp = format!("{}/mcp", self.issuer);
        request.resource = match get("resource") {
            None => api.clone(),
            Some(r) if r == api || r == mcp => r.to_owned(),
            Some(_) => fail!("invalid_target", "unknown resource"),
        };
        request.prompt = match parse_prompt(get("prompt")) {
            Some(prompt) => prompt,
            None => fail!("invalid_request", "unsupported prompt value"),
        };
        if let Some(max_age) = get("max_age") {
            match max_age.parse::<u32>() {
                Ok(max_age) => request.max_age = Some(i64::from(max_age)),
                Err(_) => fail!("invalid_request", "max_age must be a non-negative integer"),
            }
        }
        if let Some(nonce) = get("nonce") {
            if nonce.len() > MAX_ECHOED {
                fail!("invalid_request", "nonce is too long");
            }
            request.nonce = Some(nonce.to_owned());
        }
        match self.scopes(get("scope"), get("household"), &mut request) {
            Ok(()) => Ok(request),
            Err((error, description)) => Err((request, error, description)),
        }
    }

    /// `scope` and `household`, and the rules of `instance:admin`.
    fn scopes(
        &self,
        scope: Option<&str>,
        household: Option<&str>,
        request: &mut AuthorizeRequest,
    ) -> Result<(), (&'static str, &'static str)> {
        macro_rules! fail {
            ($error:literal, $description:literal) => {
                return Err(($error, $description))
            };
        }
        let Some(scopes) = scopes::requested(&request.client.id, scope, &self.modules) else {
            fail!("invalid_scope", "unknown scope");
        };
        request.scopes = scopes;
        if let Some(household) = household {
            match household.parse::<HouseholdId>() {
                Ok(household) => request.household = Some(household),
                Err(_) => fail!("invalid_request", "household is not a household ID"),
            }
        }
        if request.instance_admin() {
            if !self.may_request_instance_admin(request) {
                fail!(
                    "invalid_scope",
                    "instance:admin is not available to this client and redirect"
                );
            }
            if request.household.is_some() {
                fail!("invalid_request", "instance:admin binds no household");
            }
        }
        Ok(())
    }

    /// `instance:admin` only for a first-party client other than `stube-app`,
    /// redirecting to this instance's own origin, for `/api`, with nothing
    /// but `OpenID` scopes besides it (design.md §6).
    fn may_request_instance_admin(&self, request: &AuthorizeRequest) -> bool {
        let own_origin = Url::parse(&request.redirect_uri)
            .is_ok_and(|url| url.origin() == self.public_url.origin());
        request.client.kind == ClientKind::FirstParty
            && request.client.id != APP_CLIENT_ID
            && own_origin
            && request.resource == format!("{}/api", self.issuer)
            && request
                .scopes
                .iter()
                .all(|s| s == INSTANCE_ADMIN || OPENID_SCOPES.contains(&s.as_str()))
    }

    /// The households `account` may bind a grant to: active memberships in
    /// households that are neither deleted nor suspended, by name.
    ///
    /// # Errors
    ///
    /// [`AuthorizeError::Db`].
    pub async fn memberships(&self, account: AccountId) -> Result<Vec<Membership>, AuthorizeError> {
        let mut tx = self.db.instance_tx().await?;
        let rows: Vec<(HouseholdId, String, String, Option<OffsetDateTime>)> = sqlx::query_as(
            "SELECT h.id, h.name, m.role, m.signed_out_at FROM core.memberships m \
             JOIN core.households h ON h.id = m.household_id \
             LEFT JOIN core.household_settings s ON s.household_id = h.id \
             WHERE m.account_id = $1 AND h.deleted_at IS NULL AND s.suspended_at IS NULL \
             ORDER BY h.name, h.id",
        )
        .bind(account)
        .fetch_all(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(rows
            .into_iter()
            .filter_map(|(household, name, role, signed_out_at)| {
                Some(Membership {
                    household,
                    name,
                    role: parse_role(&role)?,
                    signed_out_at,
                })
            })
            .collect())
    }

    /// The scopes `account` granted `client` in `household` for `resource`, if any.
    ///
    /// # Errors
    ///
    /// [`AuthorizeError::Db`].
    pub async fn granted(
        &self,
        account: AccountId,
        client: &str,
        household: HouseholdId,
        resource: GrantResource,
    ) -> Result<Option<Vec<String>>, AuthorizeError> {
        let mut tx = self.db.instance_tx().await?;
        let scopes: Option<Vec<String>> = sqlx::query_scalar(
            "SELECT scopes FROM core.consent_grants \
             WHERE account_id = $1 AND client_id = $2 AND household_id = $3 AND resource = $4",
        )
        .bind(account)
        .bind(client)
        .bind(household)
        .bind(resource.as_str())
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(scopes)
    }

    /// Records that `account` granted `client` `scopes` in `household` for `resource`,
    /// adding them to an existing grant for it, in a household transaction of that
    /// household.
    ///
    /// # Errors
    ///
    /// [`AuthorizeError`].
    pub async fn record_grant(
        &self,
        account: AccountId,
        client: &str,
        household: HouseholdId,
        resource: GrantResource,
        scopes: &[String],
    ) -> Result<(), AuthorizeError> {
        let mut tx = self.household_tx(account, household).await?;
        self.upsert_grant(&mut tx, (account, client, household, resource), scopes)
            .await?;
        tx.commit()
            .await
            .map_err(|p| AuthorizeError::Household(format!("{p:?}")))
    }

    /// Records what the person approved in one household transaction: the
    /// consent grant (third-party clients only) and, for `/mcp`, every
    /// extension's `on_granted`. Either all of it is stored or none.
    ///
    /// # Errors
    ///
    /// [`AuthorizeError`]; nothing was stored.
    pub async fn record_consent(&self, approval: &Approval<'_>) -> Result<(), AuthorizeError> {
        let request = approval.request;
        let account = approval.account;
        let household = approval.household;
        let mut tx = self.household_tx(account, household).await?;
        if request.client.kind != ClientKind::FirstParty {
            let resource = self.grant_resource(&request.resource);
            self.upsert_grant(
                &mut tx,
                (account, &request.client.id, household, resource),
                approval.scopes,
            )
            .await?;
        }
        let client = ClientId::new(request.client.id.clone());
        let consent = (request.resource == self.mcp_resource()).then(|| {
            ConsentRequest::new(
                MCP_RESOURCE,
                household,
                account,
                &client,
                approval.scopes,
                approval.role,
            )
        });
        if let Some(consent) = &consent {
            self.consent
                .mcp_granted(&mut tx, consent, approval.choices)
                .await
                .map_err(AuthorizeError::Consent)?;
        }
        let committed = tx.commit().await;
        if let Some(consent) = &consent {
            self.consent.mcp_after_grant(consent);
        }
        committed.map_err(|p| AuthorizeError::Household(format!("{p:?}")))
    }

    /// A household transaction as `account` consenting in `household`.
    async fn household_tx(
        &self,
        account: AccountId,
        household: HouseholdId,
    ) -> Result<HouseholdTx, AuthorizeError> {
        let principal = Principal::mint(
            PrincipalKind::User,
            Jti::new(format!("consent:{}", account.uuid())),
            Scopes::default(),
        )
        .with_account_id(account)
        .with_household_id(household);
        let scope = TxScope::from_principal(&principal)
            .map_err(|p| AuthorizeError::Household(format!("{p:?}")))?;
        self.tx
            .begin(&scope)
            .await
            .map_err(|p| AuthorizeError::Household(format!("{p:?}")))
    }

    async fn upsert_grant(
        &self,
        tx: &mut HouseholdTx,
        (account, client, household, resource): (AccountId, &str, HouseholdId, GrantResource),
        scopes: &[String],
    ) -> Result<(), AuthorizeError> {
        sqlx::query(
            "INSERT INTO core.consent_grants (account_id, client_id, household_id, resource, scopes, updated_at) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (account_id, client_id, household_id, resource) DO UPDATE SET \
               scopes = ARRAY(SELECT DISTINCT s FROM unnest(consent_grants.scopes || EXCLUDED.scopes) s ORDER BY s), \
               updated_at = EXCLUDED.updated_at",
        )
        .bind(account)
        .bind(client)
        .bind(household)
        .bind(resource.as_str())
        .bind(scopes)
        .bind(self.clock.now())
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    /// The grant audience of a request for `resource`.
    #[must_use]
    pub fn grant_resource(&self, resource: &str) -> GrantResource {
        if resource == self.mcp_resource() {
            GrantResource::Mcp
        } else {
            GrantResource::Api
        }
    }

    /// The `/mcp` resource.
    #[must_use]
    pub fn mcp_resource(&self) -> String {
        format!("{}/mcp", self.issuer)
    }

    /// Issues an authorization code and returns the redirect that delivers
    /// it.
    ///
    /// # Errors
    ///
    /// [`AuthorizeError`].
    pub async fn issue_code(&self, grant: &CodeGrant<'_>) -> Result<String, AuthorizeError> {
        let code = OpaqueToken::generate(OpaqueKind::Bare)?;
        let now = self.clock.now();
        let request = grant.request;
        let scopes = match (grant.household, &self.household_modules) {
            (Some(household), Some(modules)) if request.client.id == WEB_CLIENT_ID => {
                let enabled = modules
                    .enabled_set(household)
                    .await
                    .map_err(AuthorizeError::Modules)?;
                scopes::for_household(grant.scopes, &enabled)
            }
            _ => grant.scopes.to_vec(),
        };
        let mut tx = self.db.instance_tx().await?;
        sqlx::query(
            "INSERT INTO core.authorization_codes (code_hash, client_id, account_id, household_id, \
               redirect_uri, code_challenge, resource, scopes, nonce, session_id, auth_time, expires_at, amr) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
        )
        .bind(code.hash().as_bytes().as_slice())
        .bind(&request.client.id)
        .bind(grant.account)
        .bind(grant.household)
        .bind(&request.redirect_uri)
        .bind(&request.code_challenge)
        .bind(&request.resource)
        .bind(&scopes)
        .bind(&request.nonce)
        .bind(grant.session)
        .bind(grant.auth_time)
        .bind(now + CODE_LIFETIME)
        .bind(grant.amr.iter().map(|a| a.as_str()).collect::<Vec<_>>())
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(redirect_location(
            &request.redirect_uri,
            &[("code", code.expose())],
            request.state.as_deref(),
            &self.issuer,
        ))
    }

    /// `query` with a marker saying the person is sent to sign in now; the
    /// resumed request accepts a session that signed in after it.
    #[must_use]
    pub fn mark_sign_in(&self, query: &str) -> String {
        let clean = Params::parse(query).canonical();
        // Microseconds, the precision of a stored `auth_time`, so a sign-in
        // earlier in the same second does not count as the requested one.
        let at = micros(self.clock.now());
        let tag = self.resume_tag(at, &clean);
        let separator = if clean.is_empty() { "" } else { "&" };
        format!("{clean}{separator}{RESUME_PARAM}={at}.{tag}")
    }

    /// `query` without its sign-in marker.
    #[must_use]
    pub fn without_marker(&self, query: &str) -> String {
        Params::parse(query).canonical()
    }

    /// Whether `query` carries the sign-in marker parameter, valid or not.
    /// Decides whether to keep the consent page in the redirect chain; never
    /// grants trust.
    #[must_use]
    pub(crate) fn has_sign_in_marker(query: &str) -> bool {
        url::form_urlencoded::parse(query.as_bytes()).any(|(name, _)| name == RESUME_PARAM)
    }

    /// When the person was sent to sign in for the request in `query`, if
    /// it carries a valid, recent marker.
    #[must_use]
    pub fn sign_in_marked_at(&self, query: &str) -> Option<OffsetDateTime> {
        let marker = url::form_urlencoded::parse(query.as_bytes())
            .find(|(k, _)| k == RESUME_PARAM)?
            .1
            .into_owned();
        let (at, tag) = marker.split_once('.')?;
        let at: i64 = at.parse().ok()?;
        let clean = Params::parse(query).canonical();
        let tag = URL_SAFE_NO_PAD.decode(tag).ok()?;
        let key = self.sealer.derive(RESUME_PURPOSE, b"");
        if !key.verify_mac(&resume_data(at, &clean), &tag) {
            return None;
        }
        let at = OffsetDateTime::from_unix_timestamp_nanos(i128::from(at) * 1000).ok()?;
        (self.clock.now() - at <= RESUME_LIFETIME).then_some(at)
    }

    fn resume_tag(&self, at: i64, query: &str) -> String {
        URL_SAFE_NO_PAD.encode(
            self.sealer
                .derive(RESUME_PURPOSE, b"")
                .mac(&resume_data(at, query)),
        )
    }
}

/// `time` in whole microseconds since the Unix epoch.
fn micros(time: OffsetDateTime) -> i64 {
    i64::try_from(time.unix_timestamp_nanos() / 1000).unwrap_or(i64::MAX)
}

fn resume_data(at: i64, query: &str) -> Vec<u8> {
    let mut data = at.to_be_bytes().to_vec();
    data.extend_from_slice(query.as_bytes());
    data
}

pub(crate) fn parse_role(role: &str) -> Option<Role> {
    Some(match role {
        "owner" => Role::Owner,
        "admin" => Role::Admin,
        "member" => Role::Member,
        "guest" => Role::Guest,
        _ => return None,
    })
}

/// `prompt`: space-separated `none`, `login` and `consent`; `none` stands
/// alone (`OpenID` Connect Core §3.1.2.1).
fn parse_prompt(value: Option<&str>) -> Option<Prompt> {
    let mut prompt = Prompt::default();
    for value in value
        .unwrap_or_default()
        .split(' ')
        .filter(|v| !v.is_empty())
    {
        match value {
            "none" => prompt.none = true,
            "login" => prompt.login = true,
            "consent" => prompt.consent = true,
            _ => return None,
        }
    }
    (!prompt.none || !(prompt.login || prompt.consent)).then_some(prompt)
}

/// Whether `challenge` is an S256 challenge: 43 base64url characters.
fn is_s256_challenge(challenge: &str) -> bool {
    challenge.len() == 43
        && challenge
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_none_stands_alone() {
        assert_eq!(parse_prompt(None), Some(Prompt::default()));
        assert!(parse_prompt(Some("login consent")).is_some_and(|p| p.login && p.consent));
        assert!(parse_prompt(Some("none")).is_some_and(|p| p.none));
        assert_eq!(parse_prompt(Some("none login")), None);
        assert_eq!(parse_prompt(Some("select_account")), None);
    }

    #[test]
    fn error_redirect_keeps_the_query_and_adds_iss() {
        let location = redirect_location(
            "https://app.example/cb?x=1",
            &[("error", "access_denied")],
            Some("s t"),
            "https://home.example",
        );
        assert_eq!(
            location,
            "https://app.example/cb?x=1&error=access_denied&state=s+t&iss=https%3A%2F%2Fhome.example"
        );
        let private = redirect_location("dev.stube.app:/oauth/callback", &[], None, "https://h");
        assert_eq!(private, "dev.stube.app:/oauth/callback?iss=https%3A%2F%2Fh");
    }

    #[test]
    fn s256_challenge_shape() {
        assert!(is_s256_challenge(&"a".repeat(43)));
        assert!(!is_s256_challenge(&"a".repeat(42)));
        assert!(!is_s256_challenge(&format!("{}=", "a".repeat(42))));
    }
}
