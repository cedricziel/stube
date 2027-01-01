//! Removing a household's data of one module (core-foundation group 18, design D14):
//! `DELETE /api/v1/household/modules/{id}/data` for owners with `core:admin`, and the job `core.module-purge`
//! that first stops and removes the module's jobs, then deletes its data and publishes
//! `dev.stube.core.module.purged` in one transaction.

use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use crate::household_jobs::problem_response;
use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{Method, StatusCode};
use axum::routing::delete;
use serde::{Deserialize, Serialize};
use stube_db::household_modules::HouseholdModulesStore;
use stube_db::{Db, ModuleTxSource};
use stube_jobs::module_purge::remove_module_jobs;
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::events::{Events, NewEvent};
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, Jobs};
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref};
use stube_sdk::scope::{HouseholdTx, TxSource as _};
use uuid::Uuid;

use stube_sdk::{
    AllContributions, BoxFuture, CORE_ID, Contributions, CoreProblem, EventType, GlobalId,
    ModuleCtx, ModuleError, Principal, PrincipalKind, Problem, PurgeHook, RouteMeta, RouteSpec,
    TxScope, default_purge,
};

/// The job that removes one module's data of one household.
pub const PURGE_JOB: &str = "core.module-purge";
/// Published once a module's data of a household is gone (design D14).
pub const MODULE_PURGED: &str = "dev.stube.core.module.purged";
/// How long the purge waits before it looks again for a running job of the module.
const JOBS_WAIT: Duration = Duration::from_secs(5);

/// A purge that is queued or running.
pub(crate) struct PendingPurge {
    id: Uuid,
    /// An admin cancelled it while it ran, and it has not stopped yet.
    cancel_requested: bool,
}

/// The purge of `module` that is queued or running in `tx`'s household.
pub(crate) async fn pending_purge(
    tx: &mut HouseholdTx,
    module: &str,
) -> Result<Option<PendingPurge>, Problem> {
    let row: Option<(Uuid, bool)> = sqlx::query_as(
        "SELECT id, cancel_requested FROM core.jobs \
         WHERE household_id = $1 AND kind = $2 AND dedup_key = $3 \
           AND state IN ('scheduled', 'pending', 'running')",
    )
    .bind(tx.household())
    .bind(PURGE_JOB)
    .bind(module)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(row.map(|(id, cancel_requested)| PendingPurge {
        id,
        cancel_requested,
    }))
}

/// Removes `module`'s data of `tx`'s household: with `hook`, run in the module's context,
/// when the module contributes one and with the default purge otherwise, and in both
/// cases the module's records, its search rows and the household's settings of the module.
///
/// # Errors
///
/// Whatever the hook returns and `internal` when the database fails; `tx` must then roll
/// back.
pub async fn purge_data(
    tx: &mut HouseholdTx,
    module: &str,
    hook: Option<(&dyn PurgeHook, &ModuleCtx)>,
) -> Result<(), Problem> {
    // Comparison bindings belong to this module through their consumer. Remove them
    // before the module's rules so locks follow comparison before rule, as on turn-off.
    stube_db::records::purge_consumer_comparisons(tx, module).await?;
    match hook {
        Some((hook, ctx)) => hook.purge(ctx, tx).await?,
        None => default_purge(tx, module).await?,
    }
    // Here and not after the event: the module may be on again by then.
    stube_db::records::purge_module(tx, module).await?;
    stube_search::purge_module(tx, module).await?;
    stube_notify::purge_module(tx, module).await?;
    stube_db::settings::delete_module(tx, module).await
}

/// The services the purge route and job use, filled once the core started.
#[derive(Clone)]
pub struct Api(Arc<Runtime>);

struct Runtime {
    db: Db,
    store: Arc<HouseholdModulesStore>,
    jobs: Arc<dyn Jobs>,
    events: Arc<dyn Events>,
    contributions: Arc<AllContributions>,
    contexts: crate::exports::Contexts,
    hooks_out_of_reach: BTreeSet<&'static str>,
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api").finish_non_exhaustive()
    }
}

impl Api {
    /// The purge service over `db` and the household-module `store`, enqueueing through
    /// the core's `jobs` and publishing through its `events`. Hooks come from
    /// `contributions` and run in their module's context of `contexts`.
    /// `hooks_out_of_reach` are the modules that have a hook which cannot run because the
    /// instance disables them.
    #[must_use]
    pub fn new(
        db: Db,
        store: Arc<HouseholdModulesStore>,
        jobs: Arc<dyn Jobs>,
        events: Arc<dyn Events>,
        contributions: Arc<AllContributions>,
        contexts: crate::exports::Contexts,
        hooks_out_of_reach: BTreeSet<&'static str>,
    ) -> Self {
        Self(Arc::new(Runtime {
            db,
            store,
            jobs,
            events,
            contributions,
            contexts,
            hooks_out_of_reach,
        }))
    }

    /// Fails when `module` has a hook that cannot run: the default purge is not what the
    /// module asked for.
    fn require_reachable_hook(&self, module: &str) -> Result<(), Problem> {
        if self.0.hooks_out_of_reach.contains(module) {
            return Err(Problem::core(CoreProblem::Conflict).with_detail(
                "enable the module on the instance first: only the running module can purge its data",
            ));
        }
        Ok(())
    }

    /// `DELETE /household/modules/{id}/data`: enqueues the purge of `module`, which the
    /// caller's household must have turned off.
    ///
    /// # Errors
    ///
    /// `forbidden` without `core/household#own`, `not-found` for a module that is not
    /// compiled in, `conflict` unless the household turned the module off, and `internal` when the database
    /// or jobs fail.
    pub async fn request(
        &self,
        ctx: &ModuleCtx,
        principal: &Principal,
        module: &str,
    ) -> Result<ModulePurgeAccepted, Problem> {
        if principal.kind() == PrincipalKind::Link {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let scope = TxScope::from_principal(principal)?;
        let mut tx = ctx.begin(&scope).await?;
        let owns = ctx
            .authz()?
            .check(
                &mut tx,
                principal,
                "own",
                &ObjectRef::new("core/household", scope.household().uuid()),
            )
            .await?;
        if !owns {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let availability = self.0.store.availability(module)?;
        self.require_reachable_hook(module)?;
        // Asked before the lock: a running purge holds it until it is done.
        if let Some(pending) = pending_purge(&mut tx, module).await? {
            if pending.cancel_requested {
                return Err(Problem::core(CoreProblem::Conflict)
                    .with_detail("the purge is being cancelled, try again"));
            }
            let job = GlobalId::from_parts(CORE_ID, "job", pending.id)
                .map_err(|error| Problem::internal(&error))?;
            return Ok(ModulePurgeAccepted {
                job: job.to_string(),
            });
        }
        // Held until commit, so the module cannot be turned on between check and enqueue.
        let choice = self.0.store.lock(&mut tx, module).await?;
        if availability.household_choice(choice) {
            return Err(Problem::core(CoreProblem::Conflict)
                .with_detail("turn the module off for this household first"));
        }
        let payload = serde_json::json!({ "module": module }).to_string();
        let job = self
            .0
            .jobs
            .enqueue(
                &mut tx,
                EnqueueRequest::new(PURGE_JOB, payload).dedup_key(module),
            )
            .await
            .map_err(|error| Problem::internal(&error))?;
        tx.commit().await?;
        Ok(ModulePurgeAccepted {
            job: job.to_string(),
        })
    }

    /// A transaction of the purge job that holds `module`'s lock, or `None` when the
    /// household turned the module on again.
    async fn begin_while_off(
        &self,
        scope: &TxScope,
        module: &str,
    ) -> Result<Option<HouseholdTx>, Problem> {
        let mut tx = ModuleTxSource::new(self.0.db.clone(), module)
            .map_err(|error| Problem::internal(&error))?
            .begin(scope)
            .await?;
        // A large library takes longer than the pool's 30 s statement limit.
        sqlx::query("SELECT set_config('statement_timeout', '15min', true)")
            .execute(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
        let availability = self.0.store.availability(module)?;
        let choice = self.0.store.lock(&mut tx, module).await?;
        if availability.household_choice(choice) {
            let household = scope.household();
            tracing::warn!(%household, module, "module is on again; nothing purged");
            return Ok(None);
        }
        self.require_reachable_hook(module)?;
        Ok(Some(tx))
    }

    /// Runs the purge `job` of `module`. The module's jobs and schedules go first; once
    /// none of its jobs runs, everything else it deletes, its event and the job's success
    /// commit together.
    async fn run(&self, job: &JobCtx, module: &str) -> Result<Attempt, Problem> {
        let scope = job
            .scope()
            .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
        let household = scope.household();
        let Some(mut tx) = self.begin_while_off(&scope, module).await? else {
            return Ok(Attempt::Done);
        };
        let running = remove_jobs(&mut tx, module).await?;
        // Committed on its own: a running job sees the request to stop only then.
        tx.commit().await?;
        if !running.is_empty() {
            return Ok(Attempt::Waiting(running));
        }
        // The lock was released in between, so the data goes only after looking again.
        let Some(mut tx) = self.begin_while_off(&scope, module).await? else {
            return Ok(Attempt::Done);
        };
        let running = remove_jobs(&mut tx, module).await?;
        if !running.is_empty() {
            tx.rollback().await?;
            return Ok(Attempt::Waiting(running));
        }
        let hook = self
            .0
            .contributions
            .get::<Box<dyn PurgeHook>>()
            .find(|(owner, _)| *owner == module)
            .map(|(_, hook)| hook.as_ref());
        match hook {
            Some(hook) => {
                let ctx = self
                    .0
                    .contexts
                    .get(module)
                    .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
                purge_data(&mut tx, module, Some((hook, &ctx))).await?;
            }
            None => purge_data(&mut tx, module, None).await?,
        }
        let subject = GlobalId::from_parts(CORE_ID, "household", household.uuid())
            .map_err(|error| Problem::internal(&error))?;
        let data = serde_json::json!({ "module": module }).to_string();
        self.0
            .events
            .publish(&mut tx, NewEvent::new(MODULE_PURGED, subject, data))
            .await
            .map_err(|error| Problem::internal(&error))?;
        // Fenced on the claim: a stale attempt rolls its deletes and event back.
        job.complete_in(&mut tx)
            .await
            .map_err(|error| Problem::internal(&error))?;
        tx.commit().await?;
        Ok(Attempt::Done)
    }
}

/// What one attempt of the purge job came to.
enum Attempt {
    Done,
    /// These kinds of the module's jobs still run; its data is untouched.
    Waiting(Vec<String>),
}

async fn remove_jobs(tx: &mut HouseholdTx, module: &str) -> Result<Vec<String>, Problem> {
    remove_module_jobs(tx, module)
        .await
        .map_err(|error| Problem::internal(&error))
}

/// The handle the core fills once its services exist. Until then the route answers
/// `not-ready` and the job retries.
#[derive(Debug, Clone, Default)]
pub struct ApiHandle(Arc<OnceLock<Api>>);

impl ApiHandle {
    /// Fills the handle; later calls change nothing.
    pub fn set(&self, api: Api) {
        let _ = self.0.set(api);
    }

    fn get(&self) -> Result<&Api, Problem> {
        self.0
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }
}

/// The response of an accepted purge.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct ModulePurgeAccepted {
    /// The job that deletes the data.
    pub job: String,
}

#[derive(Deserialize)]
struct Payload {
    module: String,
}

struct PurgeJob(ApiHandle);

impl JobHandler for PurgeJob {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Ok(Payload { module }) = serde_json::from_str(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let result = match handle.get() {
                Ok(api) => api.run(&job, &module).await,
                Err(problem) => Err(problem),
            };
            match result {
                Ok(Attempt::Done) => JobOutcome::Done,
                Ok(Attempt::Waiting(kinds)) => {
                    let household = job.scope().map(|scope| scope.household());
                    tracing::warn!(?household, module, ?kinds, "module purge waits for jobs");
                    JobOutcome::Retry {
                        after: Some(JOBS_WAIT),
                        code: ErrorCode::new("jobs-running").unwrap_or(ErrorCode::PANICKED),
                    }
                }
                Err(problem) => {
                    tracing::error!(module, problem = %problem.type_uri(), "module purge failed");
                    JobOutcome::Retry {
                        after: None,
                        code: ErrorCode::new("purge-failed").unwrap_or(ErrorCode::PANICKED),
                    }
                }
            }
        })
    }
}

/// The core part that contributes the purge route, job and event type.
pub fn contribute(
    handle: &ApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        contributions.add(EventType::new(MODULE_PURGED));
        // Never dead-lettered (R69): waiting for a running job also spends attempts.
        contributions.add(
            JobKind::new(PURGE_JOB, Arc::new(PurgeJob(handle.clone())))
                .max_attempts(i32::MAX.unsigned_abs())
                .household_visible(),
        );
        contributions.add(route(&handle));
        Ok(())
    }
}

async fn purge_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: HouseholdPrincipal,
    Path(id): Path<String>,
) -> Result<(StatusCode, Json<ModulePurgeAccepted>), Problem> {
    let accepted = handle.get()?.request(&ctx, &principal, &id).await?;
    Ok((StatusCode::ACCEPTED, Json(accepted)))
}

fn route(handle: &ApiHandle) -> RouteSpec {
    use stube_sdk::openapi::PartialSchema as _;

    let mut id = Parameter::new("id");
    id.parameter_in = ParameterIn::Path;
    id.description = Some("The module id".to_owned());
    id.schema = Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
    let mut accepted = Response::new("The purge was accepted and runs in the background");
    accepted.content.insert(
        "application/json".to_owned(),
        Content::new(Some(Ref::from_schema_name("ModulePurgeAccepted"))).into(),
    );
    let operation = OperationBuilder::new()
        .operation_id(Some("purgeHouseholdModuleData"))
        .tag("household")
        .parameter(id)
        .response("202", accepted)
        .response("404", problem_response("No such module"))
        .response(
            "409",
            problem_response(
                "The household has not turned the module off, its purge hook cannot run, or its \
                 purge is being cancelled",
            ),
        )
        .build();
    let mut components = Components::new();
    components.schemas.insert(
        "ModulePurgeAccepted".to_owned(),
        ModulePurgeAccepted::schema(),
    );
    RouteSpec::new(
        1,
        Method::DELETE,
        "/household/modules/{id}/data",
        delete(purge_route).layer(Extension(handle.clone())),
        operation,
    )
    .with_meta(RouteMeta::rest(&Method::DELETE).with_extra_scope("core:admin"))
    .with_components(components)
}
