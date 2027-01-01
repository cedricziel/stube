//! Background jobs (jobs-and-events D2): the job kinds and recurring jobs a module
//! contributes, the [`Jobs`] service it enqueues with, and the [`JobHandler`] the host
//! calls for each claimed job.
//!
//! Every type maps to WIT: payloads are JSON strings and transactions are handles.

use std::borrow::Cow;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use time::OffsetDateTime;

use crate::BoxFuture;
use crate::actions::{ActionDispatcher, ActionError};
use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, into_result,
};
use crate::ctx::CapabilityError;
use crate::events::{DeliveryTx, RecordMatch};
use crate::ids::HouseholdId;
use crate::module::Capability;
use crate::problem::{CoreProblem, Problem};
use crate::scope::{HouseholdTx, TxScope};

crate::id_kind!(Job, "core", "job");
/// `stube:core:job:<uuid>`.
pub type JobId = crate::Id<Job>;
crate::id_kind!(Schedule, "core", "schedule");
/// `stube:core:schedule:<uuid>`.
pub type ScheduleId = crate::Id<Schedule>;

/// A machine-readable failure reason: a lowercase slug matching `[a-z][a-z0-9-]{0,63}`,
/// such as `exif-unreadable`. Jobs store only the code; free-text detail belongs in logs
/// and traces (D6).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ErrorCode(Cow<'static, str>);

/// A string that is not a valid [`ErrorCode`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("error codes must match `[a-z][a-z0-9-]{{0,63}}`")]
pub struct InvalidErrorCode;

impl ErrorCode {
    /// The payload did not deserialize into the handler's payload type.
    pub const PAYLOAD_INVALID: Self = Self(Cow::Borrowed("payload-invalid"));
    /// The handler panicked.
    pub const PANICKED: Self = Self(Cow::Borrowed("panicked"));
    /// The job's lease expired before it finished.
    pub const LEASE_EXPIRED: Self = Self(Cow::Borrowed("lease-expired"));
    /// The job was cancelled.
    pub const CANCELLED: Self = Self(Cow::Borrowed("cancelled"));
    /// An event handler cannot read a snapshot record yet, because transactions older than
    /// its own are still open. A backfill then reads the page again in a new transaction,
    /// which uses no attempt; any other delivery treats it as a failure like any other.
    pub const NOT_SETTLED: Self = Self(Cow::Borrowed("not-settled"));

    /// Validates `code`.
    ///
    /// # Errors
    ///
    /// [`InvalidErrorCode`] unless `code` matches `[a-z][a-z0-9-]{0,63}`.
    pub fn new(code: impl Into<Cow<'static, str>>) -> Result<Self, InvalidErrorCode> {
        let code = code.into();
        let bytes = code.as_bytes();
        let valid = bytes.len() <= 64
            && bytes.first().is_some_and(u8::is_ascii_lowercase)
            && bytes
                .iter()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-');
        if valid {
            Ok(Self(code))
        } else {
            Err(InvalidErrorCode)
        }
    }

    /// The slug.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a handler reports for one attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum JobOutcome {
    /// The job succeeded.
    Done,
    /// The attempt failed; run again after `after`, or after the default backoff.
    Retry {
        /// The delay before the next attempt; `None` uses exponential backoff.
        after: Option<Duration>,
        /// Why it failed.
        code: ErrorCode,
    },
    /// The job can never succeed; it goes `dead` without further attempts.
    Permanent {
        /// Why it failed.
        code: ErrorCode,
    },
}

/// Why a [`Jobs`] call failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum JobError {
    /// No module contributes this job kind.
    #[error("unknown job kind `{0}`")]
    UnknownKind(String),
    /// The kind belongs to another module than the caller.
    #[error("job kind `{0}` belongs to another module")]
    ForeignKind(String),
    /// The kind's module is disabled for the household.
    #[error("module-disabled")]
    ModuleDisabled,
    /// The household is being deleted.
    #[error("household-deleted")]
    HouseholdDeleted,
    /// No such job or schedule in the household.
    #[error("not-found")]
    NotFound,
    /// The job's claim is no longer current; the handler's transaction must roll back.
    #[error("lease-lost")]
    LeaseLost,
    /// The job is not dead or cancelled; only such a job can be started again.
    #[error("the job is not dead or cancelled")]
    NotEnded,
    /// The caller lacks the host-issued authority this request requires.
    #[error("forbidden")]
    Forbidden,
    /// A request field is invalid, e.g. a payload that is not JSON or a bad cron line.
    #[error("invalid {field}: {reason}")]
    Invalid {
        /// The field.
        field: &'static str,
        /// What is wrong.
        reason: String,
    },
    /// The module did not declare the `jobs` capability.
    #[error(transparent)]
    Capability(#[from] CapabilityError),
    /// The database failed; the cause is logged.
    #[error("internal")]
    Internal,
}

impl JobError {
    /// The answer to a request whose job was refused. A module the household turned
    /// off answers like any request for it and is not replayed, so a retry runs once
    /// it is on again (core-foundation D14); a missing job is `not-found`, a refused
    /// authority is `forbidden` and a job that is not dead or cancelled is a `conflict`.
    /// Everything else is `internal`.
    #[must_use]
    pub fn into_problem(self) -> Problem {
        match self {
            Self::ModuleDisabled => Problem::core(CoreProblem::NotFound).not_replayable(),
            Self::Forbidden => Problem::core(CoreProblem::Forbidden),
            Self::NotFound => Problem::core(CoreProblem::NotFound),
            Self::NotEnded => Problem::core(CoreProblem::Conflict),
            other => Problem::internal(&other),
        }
    }
}

/// Whether a Job that holds one of this module's executions is still to come, is running, or
/// has ended. Unknown, pruned, foreign and execution-less Jobs all answer [`Self::Ended`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExecutionState {
    /// Scheduled or pending.
    Waiting,
    /// Claimed and running.
    Running,
    /// Succeeded, dead, cancelled or not this module's execution.
    Ended,
}

/// A request to run a job once, built with [`EnqueueRequest::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct EnqueueRequest {
    /// The job kind, `<module>.<name>`.
    pub kind: String,
    /// The payload, as JSON.
    pub payload: String,
    /// Not before this time; `None` runs as soon as possible.
    pub run_at: Option<OffsetDateTime>,
    /// While a job in the same household with the same kind, key and host-stamped
    /// automation root is scheduled or pending, enqueue returns it instead of adding
    /// another. Ordinary jobs have no automation root, and modules cannot supply one.
    pub dedup_key: Option<String>,
    /// Overrides the kind's attempt limit.
    pub max_attempts: Option<u32>,
}

impl EnqueueRequest {
    /// A request to run `kind` with the JSON `payload`.
    #[must_use]
    pub fn new(kind: impl Into<String>, payload: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            payload: payload.into(),
            run_at: None,
            dedup_key: None,
            max_attempts: None,
        }
    }

    /// A request for the typed payload `payload` of kind [`JobPayload::KIND`].
    ///
    /// # Errors
    ///
    /// The payload does not serialize.
    pub fn typed<P: JobPayload>(payload: &P) -> Result<Self, serde_json::Error> {
        Ok(Self::new(P::KIND, serde_json::to_string(payload)?))
    }

    /// Runs the job no earlier than `at`.
    #[must_use]
    pub const fn run_at(mut self, at: OffsetDateTime) -> Self {
        self.run_at = Some(at);
        self
    }

    /// Deduplicates against scheduled and pending jobs in the same household with the
    /// same kind, `key` and host-stamped automation root. Ordinary jobs have no automation
    /// root, and modules cannot supply one. The job that already waits starts only after
    /// the enqueuing transaction ended.
    #[must_use]
    pub fn dedup_key(mut self, key: impl Into<String>) -> Self {
        self.dedup_key = Some(key.into());
        self
    }

    /// Overrides the kind's attempt limit; [`Jobs::enqueue`] refuses 0.
    #[must_use]
    pub const fn max_attempts(mut self, max: u32) -> Self {
        self.max_attempts = Some(max);
        self
    }
}

/// A household's own recurring job, built with [`ScheduleRequest::new`]. Upserting the
/// same name replaces it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScheduleRequest {
    /// The schedule name, `<module>.<name>`, unique per household.
    pub name: String,
    /// The job kind it enqueues.
    pub kind: String,
    /// The payload, as JSON.
    pub payload: String,
    /// A 5-field cron line.
    pub cron: String,
    /// The IANA time zone the cron line is read in.
    pub timezone: String,
}

impl ScheduleRequest {
    /// A schedule `name` that enqueues `kind` with `payload` on `cron`, in UTC.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        kind: impl Into<String>,
        payload: impl Into<String>,
        cron: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            kind: kind.into(),
            payload: payload.into(),
            cron: cron.into(),
            timezone: "UTC".to_owned(),
        }
    }

    /// Reads the cron line in the IANA time zone `tz`, e.g. `Europe/Berlin`.
    #[must_use]
    pub fn timezone(mut self, tz: impl Into<String>) -> Self {
        self.timezone = tz.into();
        self
    }
}

/// The jobs service, bound to the calling module; from `ModuleCtx::jobs()`.
pub trait Jobs: Send + Sync {
    /// Enqueues a job in the transaction's household; it exists only if `tx` commits.
    /// A `max_attempts` of 0 fails with [`JobError::Invalid`].
    fn enqueue<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        req: EnqueueRequest,
    ) -> BoxFuture<'a, Result<JobId, JobError>>;

    /// Requests cancellation of a job of the transaction's household.
    fn cancel<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        id: JobId,
    ) -> BoxFuture<'a, Result<(), JobError>>;

    /// Creates or replaces the household's schedule `req.name`.
    fn upsert_schedule<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        req: ScheduleRequest,
    ) -> BoxFuture<'a, Result<ScheduleId, JobError>>;

    /// Deletes the household's schedule `name`.
    fn delete_schedule<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        name: &'a str,
    ) -> BoxFuture<'a, Result<(), JobError>>;

    /// Enqueues a job for `matched`, a host-issued match from the current `delivery`.
    /// The default refuses so a legacy implementation never falls back to an ordinary
    /// enqueue.
    ///
    /// [`JobError::Forbidden`] is final for this match: skip it and handle the rest of the
    /// event. A handler that fails instead gets the same refusal on every retry.
    fn enqueue_matched<'a>(
        &'a self,
        _delivery: &'a mut DeliveryTx,
        _matched: &'a RecordMatch,
        _req: EnqueueRequest,
    ) -> BoxFuture<'a, Result<JobId, JobError>> {
        Box::pin(async { Err(JobError::Forbidden) })
    }

    /// Reports [`ExecutionState`] for each of `jobs` in order, from one query. More than
    /// `authz::MAX_BATCH` IDs fail with [`JobError::Invalid`]. A Job that is unknown,
    /// pruned, of another module or household, or without an execution answers
    /// [`ExecutionState::Ended`]; nothing tells these apart. The default refuses.
    fn execution_states<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _jobs: &'a [JobId],
    ) -> BoxFuture<'a, Result<Vec<ExecutionState>, JobError>> {
        Box::pin(async { Err(JobError::Forbidden) })
    }

    /// Starts a dead or cancelled Job of this module's execution again in `tx`, keeping its
    /// Job ID and execution key so a repeat reaches the target's receipt. The Job must
    /// belong to this module in the transaction's household and have an execution, its live
    /// approval must still hold, and the module must be enabled; otherwise
    /// [`JobError::NotFound`], [`JobError::Forbidden`] or [`JobError::ModuleDisabled`]. A
    /// Job that is not dead or cancelled, including one that reports
    /// [`ExecutionState::Ended`] because it succeeded, fails with [`JobError::NotEnded`]. A
    /// Job that vanished meanwhile is [`JobError::NotFound`].
    ///
    /// Lock order: membership, grant, comparison, approval, the calling module's shared lock,
    /// then the Job. The caller locks its own rows after this call (household-workflows D10).
    /// Locks stay held until the caller's transaction ends, also after a refusal.
    /// [`JobError::Internal`] can leave the caller's transaction aborted, so roll back after
    /// a refusal or an error rather than committing the caller's own work beside it.
    ///
    /// The default refuses.
    fn repeat_execution<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _job: JobId,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Err(JobError::Forbidden) })
    }
}

/// Runs claimed jobs of one kind. Handlers get no open transaction: they open short
/// ones with `ctx.begin(&job.scope())` as they go.
pub trait JobHandler: Send + Sync {
    /// Runs one attempt with the JSON `payload`.
    fn run(&self, ctx: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome>;
}

/// The host's side of a running job: cancellation and fenced completion.
#[doc(hidden)]
pub trait JobControl: Send + Sync {
    /// Resolves once the job is cancelled, its lease is lost or the process shuts down.
    fn cancelled(&self) -> BoxFuture<'static, ()>;

    /// Marks the job succeeded inside `tx`, fenced by the claim token and cancellation flag.
    fn complete_in<'a>(&'a self, tx: &'a mut HouseholdTx) -> BoxFuture<'a, Result<(), JobError>>;
}

/// One running attempt of a job, given to [`JobHandler::run`]. Cheap to clone.
#[derive(Clone)]
pub struct JobCtx {
    id: JobId,
    kind: Arc<str>,
    household: Option<HouseholdId>,
    attempt: u32,
    control: Arc<dyn JobControl>,
    /// The host-stamped automation parent of this attempt, if any.
    automation_parent: Option<uuid::Uuid>,
    /// The host dispatcher for this attempt's bound action run, if any.
    action_dispatcher: Option<Arc<dyn ActionDispatcher>>,
}

impl JobCtx {
    /// The context of attempt `attempt` of job `id`; `household` is `None` for instance
    /// jobs.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn new(
        id: JobId,
        kind: &str,
        household: Option<HouseholdId>,
        attempt: u32,
        control: Arc<dyn JobControl>,
    ) -> Self {
        Self {
            id,
            kind: kind.into(),
            household,
            attempt,
            control,
            automation_parent: None,
            action_dispatcher: None,
        }
    }

    /// Carries the host-stamped automation parent into scopes this job opens; host code
    /// only.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub const fn with_automation_parent(mut self, parent: Option<uuid::Uuid>) -> Self {
        self.automation_parent = parent;
        self
    }

    /// Binds the host dispatcher for this attempt's bound action run; host code only.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn with_action_dispatcher(mut self, dispatcher: Arc<dyn ActionDispatcher>) -> Self {
        self.action_dispatcher = Some(dispatcher);
        self
    }

    /// Asks the host to run the action bound to this job's run.
    ///
    /// # Errors
    ///
    /// [`ActionError::Forbidden`] unless the host bound a dispatcher, a household and a
    /// host-stamped automation parent to this job.
    pub fn dispatch_action(&self) -> BoxFuture<'_, Result<(), ActionError>> {
        if self.household.is_none() || self.automation_parent.is_none() {
            return Box::pin(async { Err(ActionError::Forbidden) });
        }
        let Some(dispatcher) = self.action_dispatcher.clone() else {
            return Box::pin(async { Err(ActionError::Forbidden) });
        };
        Box::pin(async move { dispatcher.dispatch().await })
    }

    /// The job id.
    #[must_use]
    pub const fn job_id(&self) -> JobId {
        self.id
    }

    /// The job kind.
    #[must_use]
    pub fn kind(&self) -> &str {
        &self.kind
    }

    /// The household; `None` for instance jobs, which only the core runs.
    #[must_use]
    pub const fn household(&self) -> Option<HouseholdId> {
        self.household
    }

    /// The attempt number, starting at 1.
    #[must_use]
    pub const fn attempt(&self) -> u32 {
        self.attempt
    }

    /// Resolves once the job is cancelled, its lease is lost or the process shuts down;
    /// the handler should stop and return.
    pub fn cancelled(&self) -> BoxFuture<'static, ()> {
        self.control.cancelled()
    }

    /// The transaction scope of this job's household, for `ModuleCtx::begin`; `None` for
    /// instance jobs.
    #[must_use]
    pub fn scope(&self) -> Option<TxScope> {
        self.household.map(|household| {
            let mut scope = TxScope::mint_for_job(household, &*self.kind);
            scope.set_automation_parent(self.automation_parent);
            scope
        })
    }

    /// Marks the job succeeded inside the handler's final transaction, so its writes and
    /// the success commit together.
    ///
    /// # Errors
    ///
    /// [`JobError::LeaseLost`] when this attempt no longer owns the job or cancellation
    /// was requested; `tx` must then roll back.
    pub fn complete_in<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        self.control.complete_in(tx)
    }
}

impl fmt::Debug for JobCtx {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JobCtx")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("household", &self.household)
            .field("attempt", &self.attempt)
            .finish_non_exhaustive()
    }
}

/// A typed job payload; [`typed_handler`] deserializes it before calling the handler.
/// Typed sugar outside the WIT surface.
pub trait JobPayload: Serialize + DeserializeOwned + Send + 'static {
    /// The job kind, `<module>.<name>`.
    const KIND: &'static str;
}

/// A handler that deserializes the payload into `P` and calls `f`. A payload that does
/// not deserialize fails permanently with `payload-invalid`; `f` is not called.
pub fn typed_handler<P, F, Fut>(f: F) -> Arc<dyn JobHandler>
where
    P: JobPayload,
    F: Fn(JobCtx, P) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = JobOutcome> + Send + 'static,
{
    Arc::new(Typed(f, std::marker::PhantomData::<fn() -> P>))
}

struct Typed<F, P>(F, std::marker::PhantomData<fn() -> P>);

impl<P, F, Fut> JobHandler for Typed<F, P>
where
    P: JobPayload,
    F: Fn(JobCtx, P) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = JobOutcome> + Send + 'static,
{
    fn run(&self, ctx: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        match serde_json::from_str::<P>(&payload) {
            Ok(payload) => Box::pin((self.0)(ctx, payload)),
            Err(error) => {
                tracing::warn!(job.id = %ctx.job_id(), %error, "job payload invalid");
                Box::pin(async {
                    JobOutcome::Permanent {
                        code: ErrorCode::PAYLOAD_INVALID,
                    }
                })
            }
        }
    }
}

/// A job kind a module runs, built with [`JobKind::new`].
#[derive(Clone)]
#[non_exhaustive]
pub struct JobKind {
    /// `<module>.<name>`.
    pub kind: String,
    /// The queue its jobs run on.
    pub queue: String,
    /// -1, 0 or 1; a higher priority overtakes the household's own backlog only.
    pub priority: i8,
    /// How long a claim lasts without a heartbeat.
    pub lease: Duration,
    /// Attempts before the job goes `dead`.
    pub max_attempts: u32,
    /// Whether those who manage the household see its jobs, and may retry and cancel them.
    pub household_visible: bool,
    /// Runs the jobs.
    pub handler: Arc<dyn JobHandler>,
}

impl JobKind {
    /// Kind `kind` on queue `default`, priority 0, a 60 s lease and 10 attempts.
    #[must_use]
    pub fn new(kind: impl Into<String>, handler: Arc<dyn JobHandler>) -> Self {
        Self {
            kind: kind.into(),
            queue: "default".to_owned(),
            priority: 0,
            lease: Duration::from_secs(60),
            max_attempts: 10,
            household_visible: false,
            handler,
        }
    }

    /// Kind [`JobPayload::KIND`] run by [`typed_handler`]`(f)`, so typed enqueues and
    /// the handler always agree on the kind.
    #[must_use]
    pub fn typed<P, F, Fut>(f: F) -> Self
    where
        P: JobPayload,
        F: Fn(JobCtx, P) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = JobOutcome> + Send + 'static,
    {
        Self::new(P::KIND, typed_handler(f))
    }

    /// Runs on `queue`.
    #[must_use]
    pub fn queue(mut self, queue: impl Into<String>) -> Self {
        self.queue = queue.into();
        self
    }

    /// Sets the priority (-1, 0 or 1).
    #[must_use]
    pub const fn priority(mut self, priority: i8) -> Self {
        self.priority = priority;
        self
    }

    /// Sets the lease.
    #[must_use]
    pub const fn lease(mut self, lease: Duration) -> Self {
        self.lease = lease;
        self
    }

    /// Sets the attempt limit.
    #[must_use]
    pub const fn max_attempts(mut self, max: u32) -> Self {
        self.max_attempts = max;
        self
    }

    /// Shows the jobs to those who manage the household. Only for work that somebody with
    /// that right asked for: a kind that a save, an upload or a deletion enqueues stays with
    /// the server's administrators.
    #[must_use]
    pub const fn household_visible(mut self) -> Self {
        self.household_visible = true;
        self
    }
}

impl fmt::Debug for JobKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JobKind")
            .field("kind", &self.kind)
            .field("queue", &self.queue)
            .field("priority", &self.priority)
            .field("lease", &self.lease)
            .field("max_attempts", &self.max_attempts)
            .field("household_visible", &self.household_visible)
            .finish_non_exhaustive()
    }
}

impl Contribution for JobKind {
    const KIND: &'static str = "job-kind";

    fn key(&self) -> Option<String> {
        Some(self.kind.clone())
    }

    fn required_capability(&self) -> Option<Capability> {
        Some(Capability::Jobs)
    }
}

/// A module-declared recurring job, built with [`RecurringJob::new`]; the host upserts
/// it at startup.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RecurringJob {
    /// `<module>.<name>`.
    pub name: String,
    /// The job kind it enqueues.
    pub kind: String,
    /// The payload, as JSON.
    pub payload: String,
    /// A 5-field cron line.
    pub cron: String,
    /// The IANA time zone the cron line is read in.
    pub timezone: String,
    /// Enqueues one job per household that has the module enabled, instead of one
    /// instance job.
    pub per_household: bool,
}

impl RecurringJob {
    /// Schedule `name` that enqueues `kind` with payload `{}` on `cron`, in UTC.
    #[must_use]
    pub fn new(name: impl Into<String>, kind: impl Into<String>, cron: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind: kind.into(),
            payload: "{}".to_owned(),
            cron: cron.into(),
            timezone: "UTC".to_owned(),
            per_household: false,
        }
    }

    /// Sets the JSON payload.
    #[must_use]
    pub fn payload(mut self, payload: impl Into<String>) -> Self {
        self.payload = payload.into();
        self
    }

    /// Reads the cron line in the IANA time zone `tz`.
    #[must_use]
    pub fn timezone(mut self, tz: impl Into<String>) -> Self {
        self.timezone = tz.into();
        self
    }

    /// Fans out to every household with the module enabled. Required for every module
    /// but the core: instance jobs are core-only.
    #[must_use]
    pub const fn per_household(mut self) -> Self {
        self.per_household = true;
        self
    }
}

impl Contribution for RecurringJob {
    const KIND: &'static str = "recurring-job";

    fn key(&self) -> Option<String> {
        Some(self.name.clone())
    }

    fn required_capability(&self) -> Option<Capability> {
        Some(Capability::Jobs)
    }
}

/// Whether `name` is `<module>.<segment>[.<segment>…]` with segments matching
/// `[a-z][a-z0-9_-]*`.
pub(crate) fn has_module_prefix(module: &str, name: &str) -> bool {
    name.strip_prefix(module)
        .and_then(|rest| rest.strip_prefix('.'))
        .is_some_and(|rest| rest.split('.').all(crate::pattern::is_segment))
}

fn refuse(
    module: &'static str,
    kind: &'static str,
    item: &str,
    reason: String,
) -> ContributionError {
    ContributionError {
        modules: vec![module],
        kind,
        item: item.to_owned(),
        reason,
    }
}

/// Checks job kinds: the module's prefix, priority -1 to 1, a queue name, at least one
/// attempt and a lease of at least one second.
pub(crate) struct JobKindValidator;

impl ContributionValidator for JobKindValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut errors = Vec::new();
        for (module, job) in all.get::<JobKind>() {
            let mut fail = |reason: String| {
                errors.push(refuse(module, JobKind::KIND, &job.kind, reason));
            };
            if !has_module_prefix(module, &job.kind) {
                fail(format!("the kind must be `{module}.<name>`"));
            }
            if !(-1..=1).contains(&job.priority) {
                fail(format!("priority {} is not -1, 0 or 1", job.priority));
            }
            if !crate::pattern::is_segment(&job.queue) {
                fail(format!(
                    "queue `{}` must match `[a-z][a-z0-9_-]*`",
                    job.queue
                ));
            }
            if job.max_attempts == 0 {
                fail("max_attempts must be at least 1".to_owned());
            }
            if job.lease < Duration::from_secs(1) {
                fail("the lease must be at least 1 s".to_owned());
            }
        }
        into_result(errors)
    }
}

/// Checks recurring jobs: the module's prefix, a job kind of the same module, a JSON
/// payload, and per-household fan-out for every module but the core, which alone runs
/// instance jobs. Cron lines and time zones are checked by the jobs service at startup.
pub(crate) struct RecurringJobValidator;

impl ContributionValidator for RecurringJobValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut errors = Vec::new();
        for (module, job) in all.get::<RecurringJob>() {
            let mut fail = |reason: String| {
                errors.push(refuse(module, RecurringJob::KIND, &job.name, reason));
            };
            if !has_module_prefix(module, &job.name) {
                fail(format!("the name must be `{module}.<name>`"));
            }
            let own_kind = all
                .get::<JobKind>()
                .any(|(owner, kind)| owner == module && kind.kind == job.kind);
            if !own_kind {
                fail(format!(
                    "job kind `{}` is not one of the module's job kinds",
                    job.kind
                ));
            }
            if serde_json::from_str::<serde_json::Value>(&job.payload).is_err() {
                fail("the payload is not JSON".to_owned());
            }
            if !job.per_household && module != crate::CORE_ID {
                fail("only the core declares instance schedules; use `per_household()`".to_owned());
            }
        }
        into_result(errors)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use axum::response::IntoResponse as _;

    use super::*;
    use crate::problem::NotReplayable;

    #[test]
    fn a_job_refused_for_a_disabled_module_answers_like_the_disabled_module() {
        let refused = JobError::ModuleDisabled.into_problem();
        assert_eq!(refused.type_uri(), CoreProblem::NotFound.type_uri());
        assert!(
            refused
                .into_response()
                .extensions()
                .get::<NotReplayable>()
                .is_some(),
            "a retry after the module is on again must run"
        );

        let other = JobError::HouseholdDeleted.into_problem();
        assert_eq!(other.type_uri(), CoreProblem::Internal.type_uri());

        let missing = JobError::NotFound.into_problem();
        assert_eq!(missing.type_uri(), CoreProblem::NotFound.type_uri());
        assert_eq!(missing.status().as_u16(), 404);

        let conflict = JobError::NotEnded.into_problem();
        assert_eq!(conflict.type_uri(), CoreProblem::Conflict.type_uri());
        assert_eq!(conflict.status().as_u16(), 409);
    }

    struct NoControl;

    impl JobControl for NoControl {
        fn cancelled(&self) -> BoxFuture<'static, ()> {
            Box::pin(std::future::pending())
        }

        fn complete_in<'a>(
            &'a self,
            _tx: &'a mut HouseholdTx,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[derive(serde::Serialize, serde::Deserialize)]
    struct Thumbnail {
        file: String,
    }

    impl JobPayload for Thumbnail {
        const KIND: &'static str = "files.thumbnail";
    }

    fn ctx() -> JobCtx {
        JobCtx::new(
            JobId::new(),
            Thumbnail::KIND,
            Some(HouseholdId::new()),
            1,
            Arc::new(NoControl),
        )
    }

    #[tokio::test]
    async fn typed_handler_turns_bad_json_into_permanent_payload_invalid() {
        let called = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&called);
        let handler = typed_handler(move |_ctx, _payload: Thumbnail| {
            seen.store(true, Ordering::SeqCst);
            async { JobOutcome::Done }
        });

        let outcome = handler.run(ctx(), r#"{"fiel": 1}"#.to_owned()).await;

        assert_eq!(
            outcome,
            JobOutcome::Permanent {
                code: ErrorCode::PAYLOAD_INVALID
            }
        );
        assert!(!called.load(Ordering::SeqCst));

        let request = EnqueueRequest::typed(&Thumbnail { file: "a".into() }).unwrap();
        let kind = JobKind::typed(|_ctx, _payload: Thumbnail| async { JobOutcome::Done });
        assert_eq!(kind.kind, request.kind);
        let outcome = handler.run(ctx(), request.payload).await;
        assert_eq!(outcome, JobOutcome::Done);
        assert!(called.load(Ordering::SeqCst));
    }

    #[test]
    fn error_code_rejects_free_text() {
        for bad in [
            "cannot read holiday.jpg",
            "Exif-Unreadable",
            "-leading",
            "1digit",
            "",
            &"a".repeat(65),
        ] {
            assert_eq!(
                ErrorCode::new(bad.to_owned()),
                Err(InvalidErrorCode),
                "{bad:?}"
            );
        }
        for good in ["exif-unreadable", "a", "e2", &"a".repeat(64)] {
            assert_eq!(ErrorCode::new(good.to_owned()).unwrap().as_str(), good);
        }
        assert_eq!(ErrorCode::PAYLOAD_INVALID.as_str(), "payload-invalid");
    }

    #[test]
    fn job_ctx_scope_is_the_job_household() {
        let ctx = ctx();
        let scope = ctx.scope().unwrap();
        assert_eq!(Some(scope.household()), ctx.household());
        assert!(matches!(scope.actor(), crate::Actor::Job(j) if j.as_str() == "files.thumbnail"));
    }
}
