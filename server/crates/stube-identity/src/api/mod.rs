//! The `/api/v1` resources identity serves through the gateway (design.md §5).
//! The gateway authenticates, checks scopes and replays idempotent requests;
//! these handlers read the [`Principal`] it stored and apply identity's own
//! rules (step-up, ownership, invariants).

mod credentials;
mod device_setup;
mod document;
mod household;
mod households;
mod hub_sign_in;
mod identity_providers;
mod invitations;
mod join_rules;
mod me;
mod recovery_links;
mod service_accounts;
mod sign_out;
mod tokens;

use std::sync::{Arc, OnceLock};

use axum::Extension;
use axum::body::Bytes;
use axum::routing::MethodRouter;
use http::{HeaderValue, Method};
use serde::de::DeserializeOwned;
use stube_db::{Db, DbError};
use stube_sdk::authz::{AuthzError, ObjectRef};
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::problem::FieldError;
use stube_sdk::sealer::Sealer;
use stube_sdk::{
    AccountId, Contributions, CoreProblem, HouseholdId, IdempotencyMode, ModuleCtx, ModuleError,
    Principal, Problem, RouteMeta, RouteSpec, ScopeLevel, TxScope,
};
use time::Duration;
use url::Url;

use crate::accounts::{AccountError, Accounts};
use crate::authn::passkey::{PasskeyError, Passkeys};
use crate::authn::password::Passwords;
use crate::authn::recovery::RecoveryCodes;
use crate::clock::Clock;
use crate::config::HouseholdCreation;
use crate::device_setup::DeviceSetups;
use crate::federation::flow::Federation;
use crate::household::HouseholdStore;
use crate::invitations::Invitations;
use crate::join_rules::JoinRules;
use crate::oauth::token::device::DeviceGrants;
use crate::service_accounts::ServiceAccounts;
use crate::tokens::app_passwords::AppPasswords;
use crate::tokens::pat::PersonalAccessTokens;

/// How recent `auth_time` must be for a sensitive operation (RFC 9470).
pub const STEP_UP_MAX_AGE: Duration = Duration::minutes(10);

/// The services behind identity's REST routes.
#[derive(Clone)]
pub struct ApiServices {
    db: Db,
    clock: Arc<dyn Clock>,
    public_url: Url,
    accounts: Accounts,
    passkeys: Passkeys,
    passwords: Passwords,
    recovery: RecoveryCodes,
    households: HouseholdStore,
    invitations: Invitations,
    join_rules: JoinRules,
    service_accounts: ServiceAccounts,
    personal_access_tokens: PersonalAccessTokens,
    app_passwords: AppPasswords,
    household_creation: HouseholdCreation,
    federation: Option<Federation>,
    device_setups: DeviceSetups,
    devices: Option<DeviceGrants>,
}

impl std::fmt::Debug for ApiServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiServices").finish_non_exhaustive()
    }
}

impl ApiServices {
    /// The services on `db` for an instance at `public_url`.
    ///
    /// # Errors
    ///
    /// [`PasskeyError::Config`] when `public_url` cannot serve passkeys.
    pub fn new(
        db: Db,
        sealer: Arc<dyn Sealer>,
        public_url: &Url,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, PasskeyError> {
        let passkeys = Passkeys::new(db.clone(), public_url, clock.clone())?;
        Ok(Self::with_passkeys(db, sealer, passkeys, public_url, clock))
    }

    /// The services on `db` for an instance at `public_url`, sharing the
    /// `passkeys` service of the pages.
    #[must_use]
    pub fn with_passkeys(
        db: Db,
        sealer: Arc<dyn Sealer>,
        passkeys: Passkeys,
        public_url: &Url,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            accounts: Accounts::new(db.clone()),
            passkeys,
            passwords: Passwords::new(db.clone(), sealer.clone(), clock.clone()),
            recovery: RecoveryCodes::new(db.clone(), sealer),
            households: HouseholdStore::new(db.clone()),
            invitations: Invitations::new(db.clone(), public_url.clone(), clock.clone()),
            join_rules: JoinRules::new(db.clone()),
            service_accounts: ServiceAccounts::new(db.clone()),
            personal_access_tokens: PersonalAccessTokens::new(db.clone(), clock.clone()),
            app_passwords: AppPasswords::new(db.clone(), clock.clone()),
            household_creation: HouseholdCreation::default(),
            federation: None,
            device_setups: DeviceSetups::new(db.clone(), public_url.clone(), clock.clone()),
            devices: None,
            public_url: public_url.clone(),
            db,
            clock,
        }
    }

    /// The invitations service, shared with the `/invite/{token}` page.
    pub(crate) fn invitations(&self) -> Invitations {
        self.invitations.clone()
    }

    /// The services managing the sign-in providers of `federation`; without it
    /// those routes answer `not-ready`.
    #[must_use]
    pub fn with_federation(mut self, federation: Federation) -> Self {
        self.federation = Some(federation);
        self
    }

    /// The services making device setup links through `setups`; without them no app can
    /// be set up.
    #[must_use]
    pub fn with_device_setups(mut self, setups: DeviceSetups) -> Self {
        self.device_setups = setups;
        self
    }

    /// The services letting Hub sign other clients in through `devices`; without them
    /// those routes answer `not-ready`.
    #[must_use]
    pub fn with_devices(mut self, devices: DeviceGrants) -> Self {
        self.devices = Some(devices);
        self
    }

    /// Upstream sign-in, or `not-ready` without it.
    fn federation(&self) -> Result<&Federation, Problem> {
        self.federation
            .as_ref()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }

    /// The services with `identity.household_creation` set to `creation`.
    #[must_use]
    pub const fn with_household_creation(mut self, creation: HouseholdCreation) -> Self {
        self.household_creation = creation;
        self
    }

    /// The caller's account, once it administers the instance: an
    /// `instance:admin` token of an account that still has the flag.
    async fn instance_admin(&self, principal: &Principal) -> Result<AccountId, Problem> {
        let forbidden = || Problem::core(CoreProblem::Forbidden);
        if principal.household_id().is_some() || !principal.is_instance_admin() {
            return Err(forbidden());
        }
        let id = account_of(principal)?;
        let account = self.accounts.get(id).await.map_err(account_problem)?;
        if !account.is_some_and(|account| account.instance_admin) {
            return Err(forbidden());
        }
        Ok(id)
    }

    /// [`Self::instance_admin`] for a change, which also needs step-up.
    async fn stepped_up_admin(&self, principal: &Principal) -> Result<AccountId, Problem> {
        self.instance_admin(principal).await?;
        self.stepped_up(principal).await
    }

    /// The caller's account, after checking RFC 9470 step-up: a first-party
    /// client's token whose `auth_time` is at most [`STEP_UP_MAX_AGE`] old.
    async fn stepped_up(&self, principal: &Principal) -> Result<AccountId, Problem> {
        let account = self.first_party(principal).await?;
        match principal.auth_time() {
            Some(at) if self.clock.now() - at <= STEP_UP_MAX_AGE => Ok(account),
            _ => Err(Problem::core(CoreProblem::StepUpRequired).with_header(
                http::header::WWW_AUTHENTICATE,
                HeaderValue::from_static(
                    "Bearer error=\"insufficient_user_authentication\", max_age=600",
                ),
            )),
        }
    }

    /// The caller's account, when a first-party Stube app makes the request.
    async fn first_party(&self, principal: &Principal) -> Result<AccountId, Problem> {
        let account = account_of(principal)?;
        let first_party = match principal.client_id() {
            Some(client) => {
                let mut tx = self.db.instance_tx().await.map_err(internal)?;
                let kind: Option<String> =
                    sqlx::query_scalar("SELECT kind FROM core.oauth_clients WHERE id = $1")
                        .bind(client.as_str())
                        .fetch_optional(tx.conn())
                        .await
                        .map_err(internal)?;
                tx.commit().await.map_err(internal)?;
                kind.as_deref() == Some("first_party")
            }
            None => false,
        };
        if !first_party {
            return Err(Problem::core(CoreProblem::Forbidden)
                .with_detail("only a first-party Stube app may make this change"));
        }
        Ok(account)
    }
}

/// The services of a started identity, set once it started. Routes are
/// contributed when the server loads, before identity starts; until then
/// they answer `not-ready`.
#[derive(Debug, Clone, Default)]
pub struct ApiHandle(Arc<OnceLock<ApiServices>>);

impl ApiHandle {
    /// Fills the handle; later calls change nothing.
    pub fn set(&self, services: ApiServices) {
        let _ = self.0.set(services);
    }

    /// The `GET /api/v1/me/session` object for `principal`, as the `core_whoami` tool
    /// reports it.
    ///
    /// # Errors
    ///
    /// `forbidden` without `core:read` (or `instance:admin`), and `internal` when the
    /// database fails.
    pub async fn session(&self, principal: &Principal) -> Result<serde_json::Value, Problem> {
        self_read(principal)?;
        me::session_value(self.get()?, principal).await
    }

    /// Changes the language of `principal`'s account, as `PATCH /api/v1/me` does, for the
    /// `core_set_language` tool.
    ///
    /// # Errors
    ///
    /// `validation` for a language this server does not have, `forbidden` for a caller that
    /// is not a person, and `internal` when the database fails.
    pub async fn set_language(
        &self,
        principal: &Principal,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, Problem> {
        me::set_language(self, principal, args).await
    }

    /// The `GET /api/v1/me/households` object for `principal`, as the
    /// `core_list_households` tool reports it.
    ///
    /// # Errors
    ///
    /// `forbidden` without `core:read` (or `instance:admin`), and `internal` when the
    /// database fails.
    pub async fn households(&self, principal: &Principal) -> Result<serde_json::Value, Problem> {
        self_read(principal)?;
        me::households_value(self.get()?, principal).await
    }

    fn get(&self) -> Result<&ApiServices, Problem> {
        self.0
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }
}

/// Identity's `/api/v1` routes, served by the services `handle` holds; those
/// of `identity_providers`, `recovery_links` and `households` are instance-admin routes below
/// `/api/v1/admin`.
#[must_use]
pub fn routes(handle: &ApiHandle) -> Vec<RouteSpec> {
    let admin = identity_providers::routes()
        .into_iter()
        .chain(recovery_links::routes())
        .chain(households::routes())
        .map(|route| spec(handle, route).with_instance_admin());
    me::routes()
        .into_iter()
        .chain(credentials::routes())
        .chain(household::routes())
        .chain(invitations::routes())
        .chain(join_rules::routes())
        .chain(service_accounts::routes())
        .chain(tokens::routes())
        .chain(device_setup::routes())
        .chain(sign_out::routes())
        .chain(hub_sign_in::routes())
        .map(|route| spec(handle, route))
        .chain(admin)
        .collect()
}

/// The contribution of one route.
fn spec(handle: &ApiHandle, (method, path, id, handler): Route) -> RouteSpec {
    let op = document::describe(
        OperationBuilder::new()
            .operation_id(Some(id))
            .tag("identity"),
        method.as_str(),
        path,
    )
    .build();
    let mut meta = RouteMeta::rest(&method);
    if SEALED.contains(&(method.as_str(), path)) {
        meta = meta.with_idempotency(IdempotencyMode::ReplaySealed);
    }
    if UNSTORED.contains(&(method.as_str(), path)) {
        meta = meta.with_idempotency(IdempotencyMode::None);
    }
    if OWN_SCOPE_CHECK.contains(&(method.as_str(), path)) {
        meta = meta.with_scope(ScopeLevel::ExtraOnly);
    }
    RouteSpec::new(
        1,
        method.clone(),
        path,
        handler.layer(Extension(handle.clone())),
        op,
    )
    .with_meta(meta)
    .with_components(document::components())
}

/// Routes whose response carries a secret: a retry replays it from a sealed
/// copy (design.md §5).
const SEALED: [(&str, &str); 6] = [
    ("POST", "/me/recovery-codes"),
    ("POST", "/me/tokens"),
    ("POST", "/me/app-passwords"),
    ("POST", "/household/invitations"),
    ("POST", "/household/service-accounts"),
    ("POST", "/household/service-accounts/{id}/secret"),
];

/// Routes whose secret is not even kept sealed: a retry runs again. Its result replaces the
/// first one's, except that an unused code of `hub_sign_in` expires by itself.
const UNSTORED: [(&str, &str); 4] = [
    ("POST", "/accounts/{id}/recovery-link"),
    ("POST", "/me/device-setups"),
    ("POST", "/me/watch-sign-ins"),
    ("POST", "/me/files-provider-sign-ins"),
];

/// Requests an `instance:admin` token may make although it carries no
/// household scope: the gateway leaves the scope check to the handler
/// ([`own_scope`]: `core:read` for the reads, `core:write` for creating a
/// household and for accepting an invitation, which joins a household other
/// than the token's).
const OWN_SCOPE_CHECK: [(&str, &str); 5] = [
    ("GET", "/me"),
    ("GET", "/me/session"),
    ("GET", "/me/households"),
    ("POST", "/households"),
    ("POST", "/invitations/accept"),
];

/// The scope check of [`OWN_SCOPE_CHECK`]: `scope`, or `instance:admin`
/// (which never comes with household scopes).
fn own_scope(principal: &Principal, scope: &'static str) -> Result<(), Problem> {
    if principal.scopes().has(scope) || principal.is_instance_admin() {
        return Ok(());
    }
    let challenge = format!("Bearer error=\"insufficient_scope\", scope=\"{scope}\"");
    let mut problem = Problem::core(CoreProblem::Forbidden);
    if let Ok(value) = HeaderValue::from_str(&challenge) {
        problem = problem.with_header(http::header::WWW_AUTHENTICATE, value);
    }
    Err(problem)
}

/// [`own_scope`] for the reads: `core:read`.
fn self_read(principal: &Principal) -> Result<(), Problem> {
    own_scope(principal, "core:read")
}

/// The core part that contributes identity's `/api/v1` routes.
pub fn contribute(
    handle: &ApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        for route in routes(&handle) {
            contributions.add(route);
        }
        for type_ in [
            crate::events::MEMBERSHIP_CREATED,
            crate::events::MEMBERSHIP_UPDATED,
            crate::events::MEMBERSHIP_REMOVED,
            crate::events::ACCOUNT_DELETED,
        ] {
            contributions.add(stube_sdk::EventType::new(type_));
        }
        Ok(())
    }
}

/// One route: method, path below `/api/v1`, operation id, handler.
type Route = (Method, &'static str, &'static str, MethodRouter<ModuleCtx>);

/// The caller's account; a link visitor has none.
fn account_of(principal: &Principal) -> Result<AccountId, Problem> {
    principal
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))
}

/// The household `principal`'s token is bound to, and whether it holds
/// `permission` there; `household-required` for a token bound to none.
async fn permitted(
    ctx: &ModuleCtx,
    principal: &Principal,
    permission: &str,
) -> Result<(HouseholdId, bool), Problem> {
    let scope = TxScope::from_principal(principal)?;
    let household = scope.household();
    let object = ObjectRef::new("core/household", household.uuid());
    let mut tx = ctx.begin(&scope).await?;
    let granted = ctx
        .authz()?
        .check(&mut tx, principal, permission, &object)
        .await?;
    tx.rollback().await?;
    Ok((household, granted))
}

/// The household of `principal`'s token, once [`permitted`] grants
/// `permission`; `forbidden` otherwise.
async fn authorize(
    ctx: &ModuleCtx,
    principal: &Principal,
    permission: &str,
) -> Result<HouseholdId, Problem> {
    match permitted(ctx, principal, permission).await? {
        (household, true) => Ok(household),
        (_, false) => Err(Problem::core(CoreProblem::Forbidden)),
    }
}

/// `body` as JSON of type `T`, or `validation`.
fn json<T: DeserializeOwned>(body: &Bytes) -> Result<T, Problem> {
    serde_json::from_slice(body)
        .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))
}

/// An unexpected failure: logged, answered `internal`.
fn internal(error: impl std::error::Error + 'static) -> Problem {
    Problem::internal(&error)
}

/// The problem for a refused account operation.
fn account_problem(error: AccountError) -> Problem {
    match error {
        AccountError::InvalidUsername => {
            Problem::validation([FieldError::new("/username", error.to_string())])
        }
        AccountError::InvalidDisplayName => {
            Problem::validation([FieldError::new("/display_name", error.to_string())])
        }
        AccountError::Household(e) => {
            Problem::validation([FieldError::new("/name", e.to_string())])
        }
        AccountError::UsernameTaken
        | AccountError::AlreadyMember
        | AccountError::CredentialInUse
        | AccountError::LastInstanceAdmin
        | AccountError::NeverSignsIn
        | AccountError::DeletedJustNow
        | AccountError::PurgeStarted => {
            Problem::core(CoreProblem::Conflict).with_detail(error.to_string())
        }
        AccountError::LastOwner { household } => Problem::core(CoreProblem::Conflict)
            .with_detail(error.to_string())
            .with_extension("household_id", household),
        AccountError::NotFound => Problem::core(CoreProblem::NotFound),
        AccountError::Forbidden | AccountError::Promotion => Problem::core(CoreProblem::Forbidden),
        AccountError::VersionMismatch => Problem::core(CoreProblem::PreconditionFailed),
        // A long import holds back every change of members until it is saved.
        AccountError::Db(DbError::Sqlx(error)) => match AuthzError::of_wait(&error) {
            busy @ AuthzError::Busy => busy.into(),
            _ => internal(error),
        },
        error @ (AccountError::Db(_) | AccountError::Random(_) | AccountError::Event(_)) => {
            internal(error)
        }
    }
}
