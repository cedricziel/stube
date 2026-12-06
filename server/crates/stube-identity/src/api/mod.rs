//! The `/api/v1` resources identity serves through the gateway (design.md §5).
//! The gateway authenticates, checks scopes and replays idempotent requests;
//! these handlers read the [`Principal`] it stored and apply identity's own
//! rules (step-up, ownership, invariants).

mod credentials;
mod me;

use std::sync::{Arc, OnceLock};

use axum::Extension;
use axum::body::Bytes;
use axum::routing::MethodRouter;
use http::{HeaderValue, Method};
use serde::de::DeserializeOwned;
use stube_db::Db;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::problem::FieldError;
use stube_sdk::sealer::Sealer;
use stube_sdk::{
    AccountId, Contributions, CoreProblem, IdempotencyMode, ModuleCtx, ModuleError, Principal,
    Problem, RouteMeta, RouteSpec, ScopeLevel,
};
use time::Duration;
use url::Url;

use crate::accounts::{AccountError, Accounts};
use crate::authn::passkey::{PasskeyError, Passkeys};
use crate::authn::password::Passwords;
use crate::authn::recovery::RecoveryCodes;
use crate::clock::Clock;

/// How recent `auth_time` must be for a sensitive operation (RFC 9470).
pub const STEP_UP_MAX_AGE: Duration = Duration::minutes(10);

/// The services behind identity's REST routes.
#[derive(Clone)]
pub struct ApiServices {
    db: Db,
    clock: Arc<dyn Clock>,
    accounts: Accounts,
    passkeys: Passkeys,
    passwords: Passwords,
    recovery: RecoveryCodes,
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
        Ok(Self::with_passkeys(db, sealer, passkeys, clock))
    }

    /// The services on `db`, sharing the `passkeys` service of the pages.
    #[must_use]
    pub fn with_passkeys(
        db: Db,
        sealer: Arc<dyn Sealer>,
        passkeys: Passkeys,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            accounts: Accounts::new(db.clone()),
            passkeys,
            passwords: Passwords::new(db.clone(), sealer.clone(), clock.clone()),
            recovery: RecoveryCodes::new(db.clone(), sealer),
            db,
            clock,
        }
    }

    /// The caller's account, after checking RFC 9470 step-up: a first-party
    /// client's token whose `auth_time` is at most [`STEP_UP_MAX_AGE`] old.
    async fn stepped_up(&self, principal: &Principal) -> Result<AccountId, Problem> {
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

    fn get(&self) -> Result<&ApiServices, Problem> {
        self.0
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }
}

/// Identity's `/api/v1` routes, served by the services `handle` holds.
#[must_use]
pub fn routes(handle: &ApiHandle) -> Vec<RouteSpec> {
    me::routes()
        .into_iter()
        .chain(credentials::routes())
        .map(|(method, path, id, handler)| {
            let op = OperationBuilder::new()
                .operation_id(Some(id))
                .tag("identity")
                .build();
            let mut meta = RouteMeta::rest(&method);
            if SEALED.contains(&(method.as_str(), path)) {
                meta = meta.with_idempotency(IdempotencyMode::ReplaySealed);
            }
            if SELF_READS.contains(&(method.as_str(), path)) {
                meta = meta.with_scope(ScopeLevel::ExtraOnly);
            }
            RouteSpec::new(
                1,
                method,
                path,
                handler.layer(Extension(handle.clone())),
                op,
            )
            .with_meta(meta)
        })
        .collect()
}

/// Routes whose response carries a secret: a retry replays it from a sealed
/// copy (design.md §5).
const SEALED: [(&str, &str); 1] = [("POST", "/me/recovery-codes")];

/// Reads an `instance:admin` token may make although it carries no
/// `core:read`: the gateway leaves the scope check to [`self_read`].
const SELF_READS: [(&str, &str); 3] = [
    ("GET", "/me"),
    ("GET", "/me/session"),
    ("GET", "/me/households"),
];

/// The scope check of [`SELF_READS`]: `core:read`, or `instance:admin`
/// (which never comes with household scopes).
fn self_read(principal: &Principal) -> Result<(), Problem> {
    if principal.scopes().has("core:read") || principal.is_instance_admin() {
        Ok(())
    } else {
        Err(Problem::core(CoreProblem::Forbidden).with_header(
            http::header::WWW_AUTHENTICATE,
            HeaderValue::from_static("Bearer error=\"insufficient_scope\", scope=\"core:read\""),
        ))
    }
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
        | AccountError::LastInstanceAdmin => {
            Problem::core(CoreProblem::Conflict).with_detail(error.to_string())
        }
        AccountError::LastOwner { household } => Problem::core(CoreProblem::Conflict)
            .with_detail(error.to_string())
            .with_extension("household_id", household),
        AccountError::NotFound => Problem::core(CoreProblem::NotFound),
        AccountError::Forbidden => Problem::core(CoreProblem::Forbidden),
        AccountError::VersionMismatch => Problem::core(CoreProblem::PreconditionFailed),
        error @ AccountError::Db(_) => internal(error),
    }
}
