//! Reindex runs (search-and-activity D4).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::json;
use stube_sdk::events::NewEvent;
use stube_sdk::jobs::{EnqueueRequest, JobCtx, JobHandler, JobKind, JobOutcome, Jobs};
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::search::DocumentSource;
use stube_sdk::{BoxFuture, Contributions, GlobalId, HouseholdId, Principal, TxScope, TxSource};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::index::{ApiHandle, Progress, SearchService, apply_row, claim, error_code};

/// A durable reindex run's public status.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ToSchema)]
pub struct ReindexRun {
    /// The run ID.
    pub id: String,
    /// `queued`, `running`, `completed` or `failed`.
    pub state: String,
}

/// The job of a run that a person started: it pages the household's enabled search sources
/// and refreshes the index.
pub(crate) const RUN_JOB: &str = "core.search-run";
/// The same job for a run that the core started. Older servers used it for every run.
pub(crate) const REINDEX_JOB: &str = "core.search-reindex";
/// The queue of both, which runs one household after the other.
pub(crate) const REBUILD_QUEUE: &str = "search-rebuild";
const REINDEX_COMPLETED: &str = "dev.stube.core.reindex.completed";
const REINDEX_IN_PROGRESS: &str = "reindex-in-progress";
const MAX_ATTEMPTS: u32 = 10;

/// The two reindex jobs. They have a queue of their own, because a run takes minutes and
/// would keep a place from the jobs that follow what people do.
fn kinds(handle: &ApiHandle) -> [JobKind; 2] {
    let job = |kind| {
        JobKind::new(kind, Arc::new(ReindexJob(handle.clone())))
            .queue(REBUILD_QUEUE)
            .lease(Duration::from_secs(300))
            .max_attempts(MAX_ATTEMPTS)
    };
    [job(RUN_JOB).household_visible(), job(REINDEX_JOB)]
}

/// Registers the two reindex jobs and the completion event.
pub(crate) fn contribute(handle: &ApiHandle, contributions: &mut Contributions) {
    for kind in kinds(handle) {
        contributions.add(kind);
    }
    contributions
        .add(stube_sdk::events::EventType::new(REINDEX_COMPLETED).client_visible("manage"));
}

impl SearchService {
    /// Starts a run and enqueues its worker in the same transaction as the generation
    /// change.
    pub(crate) async fn start_reindex(
        &self,
        principal: &Principal,
        kind: Option<&str>,
    ) -> Result<ReindexRun, Problem> {
        require_manager(principal)?;
        let scope = TxScope::from_principal(principal)?;
        let requester = principal
            .account_id()
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        // Asked first: a miss of its cache takes a connection of its own.
        let module_off = match kind {
            Some(kind) => {
                let module = kind.split_once('/').map_or(kind, |(module, _)| module);
                let modules = &self.household_modules;
                !modules.is_enabled(scope.household(), module).await?
            }
            None => false,
        };
        let mut tx = self.tx_source.begin(&scope).await?;
        if !self
            .permission(&mut tx, principal, "manage", scope.household())
            .await?
        {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        if let Some(kind) = kind
            && !self.document_sources.contains_key(kind)
        {
            return Err(Problem::validation([stube_sdk::FieldError::new(
                "/type",
                "must name a declared search source",
            )]));
        }
        if module_off {
            return Err(Problem::core(CoreProblem::NotFound));
        }
        let generation = next_generation(&mut tx).await?;
        let run = self
            .enqueue_reindex(&mut tx, requester.uuid(), generation, kind)
            .await?;
        tx.commit().await?;
        Ok(run)
    }

    /// Starts one run over every source for `household`, requested by nobody, unless
    /// one is already queued or running. The refold job uses it once after an upgrade
    /// (`SYSTEM_REQUESTER`); returns whether it started one.
    pub(crate) async fn start_system_reindex(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
    ) -> Result<bool, Problem> {
        let blocked: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.search_reindex_runs \
                            WHERE household_id = core.current_household() AND kind IS NULL \
                              AND state IN ('queued', 'running'))",
        )
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        if blocked {
            return Ok(false);
        }
        let generation = next_generation(tx).await?;
        self.enqueue_reindex(tx, SYSTEM_REQUESTER, generation, None)
            .await?;
        Ok(true)
    }

    /// Reads a run that a person started, after checking `manage` in the same household
    /// transaction. The runs of the core are not found.
    pub(crate) async fn reindex_run(
        &self,
        principal: &Principal,
        id: Uuid,
    ) -> Result<ReindexRun, Problem> {
        require_manager(principal)?;
        let scope = TxScope::from_principal(principal)?;
        let mut tx = self.tx_source.begin(&scope).await?;
        if !self
            .permission(&mut tx, principal, "manage", scope.household())
            .await?
        {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let state: Option<String> = sqlx::query_scalar(
            "SELECT state FROM core.search_reindex_runs \
             WHERE household_id = $1 AND id = $2 AND requested_by <> $3",
        )
        .bind(scope.household())
        .bind(id)
        .bind(SYSTEM_REQUESTER)
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        tx.commit().await?;
        state
            .map(|state| ReindexRun {
                id: id.to_string(),
                state,
            })
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))
    }

    /// Inserts the run and its deduplicated job into `tx`.
    pub(crate) async fn enqueue_reindex(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        requester: Uuid,
        generation: i64,
        kind: Option<&str>,
    ) -> Result<ReindexRun, Problem> {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO core.search_reindex_runs \
               (id, household_id, kind, generation, state, requested_by) \
             VALUES ($1, $2, $3, $4, 'queued', $5)",
        )
        .bind(id)
        .bind(tx.household())
        .bind(kind)
        .bind(generation)
        .bind(requester)
        .execute(tx.conn())
        .await
        .map_err(|error| reindex_write_problem(&error))?;
        let job = if requester == SYSTEM_REQUESTER {
            REINDEX_JOB
        } else {
            RUN_JOB
        };
        self.jobs
            .enqueue(
                tx,
                EnqueueRequest::new(job, json!({"run_id": id}).to_string())
                    .dedup_key(format!("reindex:{}", kind.unwrap_or("*"))),
            )
            .await
            .map_err(|error| Problem::internal(&error))?;
        Ok(ReindexRun {
            id: id.to_string(),
            state: "queued".to_owned(),
        })
    }

    /// Executes one household's run, retrying any source or storage failure.
    async fn run_reindex(&self, ctx: JobCtx, payload: &str) -> JobOutcome {
        let Some(household) = ctx.household() else {
            return JobOutcome::Permanent {
                code: error_code("payload-invalid"),
            };
        };
        let Ok(payload) = serde_json::from_str::<RunPayload>(payload) else {
            return JobOutcome::Permanent {
                code: error_code("payload-invalid"),
            };
        };
        let mut cancelled = std::pin::pin!(ctx.cancelled());
        let result = tokio::select! {
            () = &mut cancelled => {
                return JobOutcome::Retry {
                    after: None,
                    code: stube_sdk::jobs::ErrorCode::CANCELLED,
                };
            }
            result = self.run_reindex_inner(&ctx, household, payload.run_id) => result,
        };
        match result {
            Ok(()) => JobOutcome::Done,
            Err(error) => {
                tracing::warn!(%error, run = %payload.run_id, "search reindex failed");
                if ctx.attempt() >= MAX_ATTEMPTS
                    && let Err(update_error) = self.fail_reindex(&ctx, payload.run_id).await
                {
                    tracing::warn!(%update_error, run = %payload.run_id, "marking search reindex failed");
                }
                JobOutcome::Retry {
                    after: None,
                    code: error_code("reindex-failed"),
                }
            }
        }
    }

    async fn run_reindex_inner(
        &self,
        ctx: &JobCtx,
        household: HouseholdId,
        run_id: Uuid,
    ) -> Result<(), String> {
        let scope = ctx.scope().ok_or("reindex job has no household scope")?;
        let mut tx = self
            .tx_source
            .begin(&scope)
            .await
            .map_err(|p| format!("{p:?}"))?;
        let run: Option<(Option<String>, i64, String)> = sqlx::query_as(
            "UPDATE core.search_reindex_runs SET state = 'running' \
             WHERE household_id = $1 AND id = $2 AND state IN ('queued', 'running') \
             RETURNING kind, generation, state",
        )
        .bind(household)
        .bind(run_id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| error.to_string())?;
        let Some((kind, generation, _)) = run else {
            let state: Option<String> = sqlx::query_scalar(
                "SELECT state FROM core.search_reindex_runs WHERE household_id = $1 AND id = $2",
            )
            .bind(household)
            .bind(run_id)
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| error.to_string())?;
            if state.as_deref() == Some("completed") {
                ctx.complete_in(&mut tx)
                    .await
                    .map_err(|error| error.to_string())?;
                tx.commit().await.map_err(|error| format!("{error:?}"))?;
                return Ok(());
            }
            return Err("reindex run is missing or not runnable".to_owned());
        };
        // Modules whose documents this run does not page to the end; the final delete
        // leaves them alone, even if they are on again by then.
        let mut unpaged: BTreeSet<String> = self
            .disabled_modules(&mut tx)
            .await
            .map_err(|error| error.to_string())?
            .into_iter()
            .collect();
        tx.commit().await.map_err(|error| format!("{error:?}"))?;

        let enabled = self
            .household_modules
            .enabled_set(household)
            .await
            .map_err(|problem| format!("{problem:?}"))?;
        let mut sources = BTreeMap::new();
        for (source_kind, source) in &self.document_sources {
            if kind
                .as_deref()
                .is_some_and(|selected| selected != source_kind)
            {
                continue;
            }
            if enabled.contains(module_of(source_kind)) {
                sources.insert(source_kind.clone(), Arc::clone(source));
            } else {
                unpaged.insert(module_of(source_kind).to_owned());
            }
        }
        for (source_kind, source) in sources {
            if !self
                .page_source(&scope, &source_kind, source.as_ref())
                .await?
            {
                unpaged.insert(module_of(&source_kind).to_owned());
            }
        }

        loop {
            match self.drain_batch(ctx, false).await? {
                Progress::More => {}
                Progress::Done => break,
                Progress::Failed => return Err("one or more search rows failed".to_owned()),
            }
        }
        self.finish_reindex(ctx, household, run_id, generation, kind.as_deref(), unpaged)
            .await
    }

    /// Pages `source` and queues its documents. `false` when its module was turned
    /// off, or its choice written, before the last page was queued.
    async fn page_source(
        &self,
        scope: &TxScope,
        source_kind: &str,
        source: &dyn DocumentSource,
    ) -> Result<bool, String> {
        let module = module_of(source_kind);
        let mut cursor = None;
        let mut seen_cursors = HashSet::new();
        loop {
            let written = self.choice_written(scope, module).await?;
            let page = source
                .page(scope, cursor.clone())
                .await
                .map_err(|problem| format!("source {source_kind} failed: {problem:?}"))?;
            let mut tx = self
                .tx_source
                .begin(scope)
                .await
                .map_err(|p| format!("{p:?}"))?;
            if !self
                .hold_unchanged(&mut tx, module, written.as_deref())
                .await?
            {
                return Ok(false);
            }
            for document in page.documents {
                let document_kind = format!("{}/{}", document.id.module(), document.id.type_name());
                if document_kind != source_kind {
                    return Err(format!("source {source_kind} returned {document_kind}"));
                }
                self.submit(&mut tx, document, true)
                    .await
                    .map_err(|error| error.to_string())?;
            }
            tx.commit().await.map_err(|error| format!("{error:?}"))?;
            let Some(next) = page.next_cursor else {
                return Ok(true);
            };
            if !seen_cursors.insert(next.clone()) {
                return Err(format!("source {source_kind} repeated its cursor"));
            }
            cursor = Some(next);
        }
    }

    /// When the household last wrote its choice for `module`, if it ever did.
    async fn choice_written(
        &self,
        scope: &TxScope,
        module: &str,
    ) -> Result<Option<String>, String> {
        let mut tx = self
            .tx_source
            .begin(scope)
            .await
            .map_err(|p| format!("{p:?}"))?;
        let written = written_at(&mut tx, module).await?;
        tx.commit().await.map_err(|error| format!("{error:?}"))?;
        Ok(written)
    }

    /// Whether `module` is still on and its choice untouched since `written`, holding
    /// it so until `tx` ends. A module purge does not wait for this core job, so a
    /// page it read may be from before a purge; a purge needs the module turned off,
    /// which writes the choice.
    async fn hold_unchanged(
        &self,
        tx: &mut stube_sdk::HouseholdTx,
        module: &str,
        written: Option<&str>,
    ) -> Result<bool, String> {
        let unchanged = async |tx: &mut stube_sdk::HouseholdTx| {
            let disabled = self
                .disabled_modules(tx)
                .await
                .map_err(|error| error.to_string())?;
            Ok::<_, String>(
                !disabled.iter().any(|candidate| candidate == module)
                    && written_at(tx, module).await?.as_deref() == written,
            )
        };
        // Read before locking: a purge holds the lock for as long as it deletes.
        if !unchanged(tx).await? {
            return Ok(false);
        }
        let household = tx.household();
        stube_jobs::lock_shared(tx.conn(), household, module)
            .await
            .map_err(|error| error.to_string())?;
        unchanged(tx).await
    }

    async fn fail_reindex(&self, ctx: &JobCtx, run_id: Uuid) -> Result<(), String> {
        let scope = ctx.scope().ok_or("reindex job has no household scope")?;
        let mut tx = self
            .tx_source
            .begin(&scope)
            .await
            .map_err(|p| format!("{p:?}"))?;
        let kind: Option<Option<String>> = sqlx::query_scalar(
            "UPDATE core.search_reindex_runs SET state = 'failed', finished_at = now(), \
             error = 'reindex failed' WHERE household_id = $1 AND id = $2 AND state <> 'completed' \
             RETURNING kind",
        )
        .bind(tx.household())
        .bind(run_id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| error.to_string())?;
        if let Some(kind) = kind {
            tracing::warn!(run = %run_id, kind = kind.as_deref().unwrap_or("*"), "search reindex gave up");
        }
        tx.commit().await.map_err(|error| format!("{error:?}"))
    }

    async fn finish_reindex(
        &self,
        ctx: &JobCtx,
        household: HouseholdId,
        run_id: Uuid,
        generation: i64,
        kind: Option<&str>,
        mut kept: BTreeSet<String>,
    ) -> Result<(), String> {
        let scope = ctx.scope().ok_or("reindex job has no household scope")?;
        let mut tx = self
            .tx_source
            .begin(&scope)
            .await
            .map_err(|p| format!("{p:?}"))?;
        // The settings row first and exclusively, before the advisory lock, matching the
        // drain's order; a shared read first would deadlock with another run's.
        let (current_generation, language) = self
            .generation_exclusive(&mut tx)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("core.search-index:{household}"))
            .execute(tx.conn())
            .await
            .map_err(|error| error.to_string())?;
        let disabled = self
            .disabled_modules(&mut tx)
            .await
            .map_err(|e| e.to_string())?;
        loop {
            let rows = claim(&mut tx, household, &disabled)
                .await
                .map_err(|error| error.to_string())?;
            if rows.is_empty() {
                break;
            }
            for row in rows {
                apply_row(&mut tx, &row, current_generation, &language).await?;
            }
        }
        kept.extend(disabled);
        if let Some(kind) = kind {
            if !kept.contains(module_of(kind)) {
                sqlx::query(
                "DELETE FROM core.search_documents WHERE household_id = $1 AND kind = $2 AND generation < $3",
            )
            .bind(household)
            .bind(kind)
            .bind(generation)
            .execute(tx.conn())
            .await
            .map_err(|error| error.to_string())?;
            }
        } else {
            sqlx::query(
                "DELETE FROM core.search_documents WHERE household_id = $1 AND generation < $2 \
                 AND split_part(kind, '/', 1) <> ALL($3)",
            )
            .bind(household)
            .bind(generation)
            .bind(kept.into_iter().collect::<Vec<_>>())
            .execute(tx.conn())
            .await
            .map_err(|error| error.to_string())?;
        }
        let requester: Uuid = sqlx::query_scalar(
            "UPDATE core.search_reindex_runs SET state = 'completed', finished_at = now(), error = NULL \
             WHERE household_id = $1 AND id = $2 RETURNING requested_by",
        )
        .bind(household)
        .bind(run_id)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| error.to_string())?;
        // Runs that the core starts are its own work and are not announced.
        if requester != SYSTEM_REQUESTER {
            let event = NewEvent::new(
                REINDEX_COMPLETED,
                GlobalId::from_parts(stube_sdk::CORE_ID, "household", household.uuid())
                    .map_err(|error| error.to_string())?,
                json!({"id": run_id, "kind": kind}).to_string(),
            );
            self.events
                .as_ref()
                .ok_or("search events service is not configured")?
                .publish(&mut tx, event)
                .await
                .map_err(|error| error.to_string())?;
        }
        ctx.complete_in(&mut tx)
            .await
            .map_err(|error| error.to_string())?;
        tx.commit().await.map_err(|error| format!("{error:?}"))
    }
}

impl JobHandler for ReindexJob {
    fn run(&self, ctx: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Some(service) = handle.get() else {
                return JobOutcome::Retry {
                    after: Some(Duration::from_millis(500)),
                    code: error_code("not-ready"),
                };
            };
            service.run_reindex(ctx, &payload).await
        })
    }
}

#[derive(Debug)]
struct ReindexJob(ApiHandle);

#[derive(Deserialize)]
struct RunPayload {
    run_id: Uuid,
}

/// The `requested_by` of a run no person asked for.
pub(crate) const SYSTEM_REQUESTER: Uuid = Uuid::nil();

/// Moves the household's index generation on, creating its settings row on first use.
pub(crate) async fn next_generation(tx: &mut stube_sdk::HouseholdTx) -> Result<i64, Problem> {
    sqlx::query_scalar(
        "INSERT INTO core.search_settings (household_id, generation) VALUES ($1, 2) \
         ON CONFLICT (household_id) DO UPDATE \
            SET generation = core.search_settings.generation + 1, updated_at = now() \
         RETURNING generation",
    )
    .bind(tx.household())
    .fetch_one(tx.conn())
    .await
    .map_err(|error| reindex_write_problem(&error))
}

fn module_of(kind: &str) -> &str {
    kind.split_once('/').map_or(kind, |(module, _)| module)
}

async fn written_at(
    tx: &mut stube_sdk::HouseholdTx,
    module: &str,
) -> Result<Option<String>, String> {
    sqlx::query_scalar(
        "SELECT updated_at::text FROM core.household_modules \
         WHERE household_id = $1 AND module_id = $2",
    )
    .bind(tx.household())
    .bind(module)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| error.to_string())
}

fn require_manager(principal: &Principal) -> Result<(), Problem> {
    if principal.kind() == stube_sdk::PrincipalKind::Link || principal.account_id().is_none() {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    Ok(())
}

fn reindex_write_problem(error: &sqlx::Error) -> Problem {
    stube_sdk::database::note(error);
    let active_run = error.as_database_error().is_some_and(|database| {
        database.code().as_deref() == Some("23505")
            && database.constraint() == Some("search_reindex_active")
    });
    if active_run {
        Problem::module(
            "search",
            REINDEX_IN_PROGRESS,
            http::StatusCode::CONFLICT,
            "A reindex run is already active for this scope",
        )
    } else {
        Problem::internal(error)
    }
}

#[cfg(test)]
mod tests {
    mod queues;

    use std::sync::{Arc, Mutex, RwLock};

    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_jobs::KindRegistry;
    use stube_jobs::events::{EventTypes, ModuleEvents};
    use stube_sdk::contributions::{self, Validators};
    use stube_sdk::events::EventType;
    use stube_sdk::jobs::{JobControl, JobError, JobHandler, JobId, JobKind, JobOutcome};
    use stube_sdk::search::{DocumentPage, DocumentSource, EmbeddingSpace, IndexDocument};
    use stube_sdk::{
        AccountId, BoxFuture, Capability, Contributions, HouseholdId, HouseholdTx, Manifest,
        Module, ModuleError, ModulesConfig, Principal, PrincipalKind, Problem, Registry, Scopes,
        SharedMetrics, TxScope, TxSource,
    };
    use time::OffsetDateTime;
    use tokio::sync::Barrier;
    use uuid::Uuid;

    use crate::{ApiHandle, SearchConfig, SearchService};

    const MODULE: &str = "notes";
    /// A job of the queue that most jobs share.
    const OTHER_JOB: &str = "core.other";
    const REINDEX_JOB: &str = "core.search-reindex";
    const RUN_JOB: &str = "core.search-run";
    const REINDEX_IN_PROGRESS: &str = "reindex-in-progress";
    const REINDEX_COMPLETED: &str = "dev.stube.core.reindex.completed";

    #[derive(Default)]
    struct TestSource {
        documents: RwLock<Vec<IndexDocument>>,
        page_gate: Mutex<Option<Arc<PageGate>>>,
    }

    impl TestSource {
        fn replace(&self, documents: Vec<IndexDocument>) {
            *self.documents.write().unwrap() = documents;
        }

        fn pause_first_page(&self) -> Arc<PageGate> {
            let gate = Arc::new(PageGate {
                entered: Barrier::new(2),
                release: Barrier::new(2),
            });
            *self.page_gate.lock().unwrap() = Some(Arc::clone(&gate));
            gate
        }
    }

    struct PageGate {
        entered: Barrier,
        release: Barrier,
    }

    impl DocumentSource for TestSource {
        fn page<'a>(
            &'a self,
            _scope: &'a TxScope,
            cursor: Option<String>,
        ) -> BoxFuture<'a, Result<DocumentPage, Problem>> {
            let documents = if cursor.is_none() {
                self.documents.read().unwrap().clone()
            } else {
                Vec::new()
            };
            let gate = if cursor.is_none() {
                self.page_gate.lock().unwrap().take()
            } else {
                None
            };
            Box::pin(async move {
                if let Some(gate) = gate {
                    gate.entered.wait().await;
                    gate.release.wait().await;
                }
                Ok(DocumentPage::new(documents, None))
            })
        }
    }

    struct Notes(Arc<TestSource>);

    impl Module for Notes {
        fn manifest(&self) -> Manifest {
            Manifest::new(MODULE, "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Search])
        }

        fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
            contributions.add(
                stube_sdk::search::SearchSource::new("notes/note", self.0.clone())
                    .space(EmbeddingSpace::new("clip", 4, 0.3)),
            );
            Ok(())
        }
    }

    #[derive(Debug)]
    struct Noop;

    impl JobHandler for Noop {
        fn run(
            &self,
            _ctx: stube_sdk::jobs::JobCtx,
            _payload: String,
        ) -> BoxFuture<'static, JobOutcome> {
            Box::pin(async { JobOutcome::Done })
        }
    }

    #[derive(Debug)]
    struct Control;

    impl JobControl for Control {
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

    struct Fixture {
        db: TestDb,
        household: HouseholdId,
        source: Arc<TestSource>,
        service: Arc<SearchService>,
        handle: ApiHandle,
        enabled: Arc<crate::testing::EnabledModules>,
        kinds: Arc<KindRegistry>,
    }

    impl Fixture {
        async fn new() -> Self {
            let db = TestDb::with_max_connections(10).await.unwrap();
            migrate(
                db.db(),
                &[
                    stube_db::core_migrations(),
                    stube_jobs::migrations(),
                    crate::migrations(),
                ],
            )
            .await
            .unwrap();
            let household = Households::new(db.db().clone())
                .create("reindex")
                .await
                .unwrap()
                .id;
            let source = Arc::new(TestSource::default());
            let mut registry = Registry::default();
            registry.provide(Capability::Search);
            registry
                .register(Box::new(Notes(Arc::clone(&source))))
                .unwrap();
            let order = registry.resolve(&ModulesConfig::default()).unwrap();
            let contributions = Arc::new(
                contributions::collect(&order, &Validators::new())
                    .unwrap()
                    .contributions,
            );
            let mut event_types = EventTypes::default();
            event_types.register(
                stube_sdk::CORE_ID,
                EventType::new(REINDEX_COMPLETED).client_visible("manage"),
            );
            let handle = ApiHandle::default();
            let enabled = Arc::new(crate::testing::EnabledModules::for_sources(&contributions));
            let mut kinds = KindRegistry::from_contributions(&contributions, |_| true);
            kinds.register(stube_sdk::CORE_ID, crate::index::drain_kind(&handle));
            kinds.register(stube_sdk::CORE_ID, JobKind::new(OTHER_JOB, Arc::new(Noop)));
            for kind in super::kinds(&handle) {
                kinds.register(stube_sdk::CORE_ID, kind);
            }
            let kinds = Arc::new(kinds);
            let service = Arc::new(
                SearchService::new(
                    db.db().clone(),
                    Arc::clone(&kinds),
                    &contributions,
                    &SharedMetrics::default(),
                    &SearchConfig::default(),
                    Arc::new(crate::testing::Grants::allowing(&["manage"])),
                    enabled.clone(),
                )
                .with_events(Arc::new(ModuleEvents::new(
                    stube_sdk::CORE_ID,
                    Arc::new(event_types),
                ))),
            );
            handle.set(Arc::clone(&service));
            Self {
                db,
                household,
                source,
                service,
                handle,
                enabled,
                kinds,
            }
        }

        async fn household_tx(&self) -> HouseholdTx {
            stube_db::ModuleTxSource::core(self.db.db().clone())
                .begin(&TxScope::for_job(self.household, "test"))
                .await
                .unwrap()
        }

        /// Stores the household's choice for the module, as `PUT` does.
        async fn choose(&self, enabled: bool) {
            let mut tx = self.household_tx().await;
            modules_store(&self.db)
                .set(&mut tx, MODULE, enabled, None)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        /// Holds the lock the run's drain and final delete need, so a test can act
        /// after the run paged and before it deletes.
        async fn hold_index(&self) -> HouseholdTx {
            let mut tx = self.household_tx().await;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                .bind(format!("core.search-index:{}", self.household))
                .execute(tx.conn())
                .await
                .unwrap();
            tx
        }

        /// Waits until something in this database waits for an advisory lock.
        async fn blocked(&self) {
            let waiting = async {
                loop {
                    let mut tx = self.db.db().instance_tx().await.unwrap();
                    let waiters: i64 = sqlx::query_scalar(
                        "SELECT count(*) FROM pg_locks l JOIN pg_database d ON d.oid = l.database \
                         WHERE d.datname = current_database() AND l.locktype = 'advisory' \
                         AND NOT l.granted",
                    )
                    .fetch_one(tx.conn())
                    .await
                    .unwrap();
                    tx.commit().await.unwrap();
                    if waiters > 0 {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
            };
            tokio::time::timeout(std::time::Duration::from_secs(20), waiting)
                .await
                .expect("the run never waited for the lock");
        }

        async fn pending(&self) -> i64 {
            let mut tx = self.household_tx().await;
            let count = sqlx::query_scalar("SELECT count(*) FROM core.search_pending")
                .fetch_one(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            count
        }

        fn admin(&self) -> Principal {
            Principal::mint(
                PrincipalKind::User,
                stube_sdk::Jti::new("reindex-test"),
                Scopes::default(),
            )
            .with_account_id(AccountId::new())
            .with_household_id(self.household)
            .with_membership_role(stube_sdk::Role::Owner)
        }

        async fn seed(&self, id: Uuid, title: &str) {
            let mut tx = stube_db::ModuleTxSource::core(self.db.db().clone())
                .begin(&TxScope::for_job(self.household, "test"))
                .await
                .unwrap();
            sqlx::query(
                "INSERT INTO core.search_settings (household_id) VALUES ($1) \
                 ON CONFLICT (household_id) DO NOTHING",
            )
            .bind(self.household)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.search_documents \
                 (household_id, object_id, kind, revision, title, body, lang, facets, \
                  created_at, updated_at, generation, tsv) \
                 VALUES ($1, $2, 'notes/note', 1, $3, 'body', 'simple', '{}', \
                         now(), now(), 1, to_tsvector('simple', $3 || ' body'))",
            )
            .bind(self.household)
            .bind(id)
            .bind(title)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        async fn start(&self) -> Uuid {
            self.service
                .put_settings(&self.admin(), "english")
                .await
                .unwrap();
            let mut tx = stube_db::ModuleTxSource::core(self.db.db().clone())
                .begin(&TxScope::for_job(self.household, "test"))
                .await
                .unwrap();
            let id = sqlx::query_scalar(
                "SELECT id FROM core.search_reindex_runs WHERE household_id = $1",
            )
            .bind(self.household)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            id
        }

        async fn run(&self, id: Uuid) -> JobOutcome {
            let ctx = stube_sdk::jobs::JobCtx::new(
                JobId::new(),
                REINDEX_JOB,
                Some(self.household),
                1,
                Arc::new(Control),
            );
            super::ReindexJob(self.handle.clone())
                .run(ctx, serde_json::json!({"run_id": id}).to_string())
                .await
        }

        /// A queued run over `kind` that nobody started through the API.
        async fn queue_run(&self, kind: &str) -> Uuid {
            let mut tx = self.household_tx().await;
            let (generation, _) = self.service.generation(&mut tx).await.unwrap();
            let id = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO core.search_reindex_runs \
                   (id, household_id, kind, generation, state, requested_by) \
                 VALUES ($1, $2, $3, $4, 'queued', $5)",
            )
            .bind(id)
            .bind(self.household)
            .bind(kind)
            .bind(generation)
            .bind(super::SYSTEM_REQUESTER)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            id
        }

        /// Waits until two statements wait for the household's settings row.
        async fn two_wait_for_the_settings_row(&self) {
            let waiting = async {
                loop {
                    let mut tx = self.db.db().instance_tx().await.unwrap();
                    let waiters: i64 = sqlx::query_scalar(
                        "SELECT count(*) FROM pg_stat_activity \
                         WHERE datname = current_database() AND wait_event_type = 'Lock' \
                         AND query LIKE '%core.search_settings%'",
                    )
                    .fetch_one(tx.conn())
                    .await
                    .unwrap();
                    tx.commit().await.unwrap();
                    if waiters >= 2 {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                }
            };
            tokio::time::timeout(std::time::Duration::from_secs(20), waiting)
                .await
                .expect("the runs never waited for the settings row");
        }

        fn spawn_run(&self, id: Uuid) -> tokio::task::JoinHandle<JobOutcome> {
            let handle = self.handle.clone();
            let household = self.household;
            tokio::spawn(async move {
                let ctx = stube_sdk::jobs::JobCtx::new(
                    JobId::new(),
                    REINDEX_JOB,
                    Some(household),
                    1,
                    Arc::new(Control),
                );
                super::ReindexJob(handle)
                    .run(ctx, serde_json::json!({"run_id": id}).to_string())
                    .await
            })
        }

        async fn document(&self, id: Uuid) -> Option<(String, i64)> {
            let mut tx = stube_db::ModuleTxSource::core(self.db.db().clone())
                .begin(&TxScope::for_job(self.household, "test"))
                .await
                .unwrap();
            let row = sqlx::query_as(
                "SELECT title, generation FROM core.search_documents \
                 WHERE household_id = $1 AND object_id = $2",
            )
            .bind(self.household)
            .bind(id)
            .fetch_optional(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            row
        }

        async fn submit_during_run(&self, document: IndexDocument) {
            let mut tx = self
                .service
                .tx_source
                .begin(&TxScope::for_job(
                    self.household,
                    crate::index::SEARCH_INDEX_JOB,
                ))
                .await
                .unwrap();
            self.service.submit(&mut tx, document, false).await.unwrap();
            tx.commit().await.unwrap();
        }
    }

    fn modules_store(db: &TestDb) -> stube_db::household_modules::HouseholdModulesStore {
        stube_db::household_modules::HouseholdModulesStore::new(
            db.db().clone(),
            [stube_db::household_modules::ModuleAvailability {
                id: MODULE.to_owned(),
                default_enabled: true,
                instance_enabled: true,
            }],
        )
    }

    fn note(id: Uuid, revision: i64, title: &str) -> IndexDocument {
        let now = OffsetDateTime::now_utc();
        IndexDocument::new(
            stube_sdk::GlobalId::from_parts(MODULE, "note", id).unwrap(),
            revision,
            title,
            "body",
            now,
            now,
        )
    }

    #[tokio::test]
    async fn unchanged_documents_survive() {
        let fixture = Fixture::new().await;
        let id = Uuid::now_v7();
        fixture.seed(id, "old title").await;
        fixture.source.replace(vec![note(id, 1, "refreshed title")]);

        let run = fixture.start().await;
        assert!(matches!(fixture.run(run).await, JobOutcome::Done));

        assert_eq!(
            fixture.document(id).await,
            Some(("refreshed title".to_owned(), 2))
        );
    }

    #[tokio::test]
    async fn write_during_run_survives() {
        let fixture = Fixture::new().await;
        let id = Uuid::now_v7();
        fixture.source.replace(Vec::new());
        let gate = fixture.source.pause_first_page();
        let run = fixture.start().await;
        let handle = fixture.handle.clone();
        let household = fixture.household;
        let task = tokio::spawn(async move {
            let ctx = stube_sdk::jobs::JobCtx::new(
                JobId::new(),
                REINDEX_JOB,
                Some(household),
                1,
                Arc::new(Control),
            );
            super::ReindexJob(handle)
                .run(ctx, serde_json::json!({"run_id": run}).to_string())
                .await
        });

        gate.entered.wait().await;
        fixture
            .submit_during_run(note(id, 1, "new during scan"))
            .await;
        gate.release.wait().await;

        assert!(matches!(task.await.unwrap(), JobOutcome::Done));
        assert_eq!(
            fixture.document(id).await,
            Some(("new during scan".to_owned(), 2))
        );
    }

    /// The purge does not wait for this core job, which may hold a page it read before.
    #[tokio::test]
    async fn a_page_read_before_a_module_purge_is_not_queued() {
        let fixture = Fixture::new().await;
        let id = Uuid::now_v7();
        fixture.source.replace(vec![note(id, 1, "purged")]);
        let gate = fixture.source.pause_first_page();
        let run = fixture.start().await;
        let purge = async {
            gate.entered.wait().await;
            fixture.choose(false).await;
            let mut tx = fixture.household_tx().await;
            crate::purge_module(&mut tx, MODULE).await.unwrap();
            tx.commit().await.unwrap();
            gate.release.wait().await;
        };

        let (outcome, ()) = tokio::join!(fixture.run(run), purge);

        assert!(matches!(outcome, JobOutcome::Done));
        assert_eq!(fixture.pending().await, 0);
        assert_eq!(fixture.document(id).await, None);
    }

    #[tokio::test]
    async fn a_page_read_before_a_purge_and_a_reenable_is_not_queued() {
        let fixture = Fixture::new().await;
        let id = Uuid::now_v7();
        fixture.source.replace(vec![note(id, 1, "purged")]);
        let gate = fixture.source.pause_first_page();
        let run = fixture.start().await;
        let purge = async {
            gate.entered.wait().await;
            fixture.choose(false).await;
            let mut tx = fixture.household_tx().await;
            crate::purge_module(&mut tx, MODULE).await.unwrap();
            tx.commit().await.unwrap();
            fixture.choose(true).await;
            gate.release.wait().await;
        };

        let (outcome, ()) = tokio::join!(fixture.run(run), purge);

        assert!(matches!(outcome, JobOutcome::Done));
        assert_eq!(fixture.pending().await, 0);
        assert_eq!(fixture.document(id).await, None);
    }

    /// The first read says the module is on; only the lock and the read after it see
    /// the purge that was already running.
    #[tokio::test]
    async fn a_page_waits_for_a_running_purge_and_is_not_queued() {
        let fixture = Fixture::new().await;
        let id = Uuid::now_v7();
        fixture.source.replace(vec![note(id, 1, "purged")]);
        let run = fixture.start().await;
        let mut purging = fixture.household_tx().await;
        modules_store(&fixture.db)
            .lock(&mut purging, MODULE)
            .await
            .unwrap();
        let purge = async {
            fixture.blocked().await;
            modules_store(&fixture.db)
                .set(&mut purging, MODULE, false, None)
                .await
                .unwrap();
            crate::purge_module(&mut purging, MODULE).await.unwrap();
            purging.commit().await.unwrap();
        };

        let (outcome, ()) = tokio::join!(fixture.run(run), purge);

        assert!(matches!(outcome, JobOutcome::Done));
        assert_eq!(fixture.pending().await, 0);
    }

    #[tokio::test]
    async fn a_module_turned_off_and_on_during_a_page_keeps_its_documents() {
        let fixture = Fixture::new().await;
        let id = Uuid::now_v7();
        fixture.seed(id, "still there").await;
        fixture.source.replace(vec![note(id, 1, "still there")]);
        let gate = fixture.source.pause_first_page();
        let run = fixture.start().await;
        let toggle = async {
            gate.entered.wait().await;
            fixture.choose(false).await;
            let held = fixture.hold_index().await;
            gate.release.wait().await;
            fixture.blocked().await;
            fixture.choose(true).await;
            held.commit().await.unwrap();
        };

        let (outcome, ()) = tokio::join!(fixture.run(run), toggle);

        assert!(matches!(outcome, JobOutcome::Done));
        assert!(fixture.document(id).await.is_some());
    }

    #[tokio::test]
    async fn a_module_off_at_the_start_and_turned_on_during_the_run_keeps_its_documents() {
        let fixture = Fixture::new().await;
        let id = Uuid::now_v7();
        fixture.seed(id, "still there").await;
        fixture.source.replace(vec![note(id, 1, "still there")]);
        let run = fixture.start().await;
        fixture.choose(false).await;
        fixture.enabled.disable(MODULE);
        let held = fixture.hold_index().await;
        let toggle = async {
            fixture.blocked().await;
            fixture.choose(true).await;
            fixture.enabled.enable(MODULE);
            held.commit().await.unwrap();
        };

        let (outcome, ()) = tokio::join!(fixture.run(run), toggle);

        assert!(matches!(outcome, JobOutcome::Done));
        assert!(fixture.document(id).await.is_some());
    }

    #[tokio::test]
    async fn vanished_document_removed() {
        let fixture = Fixture::new().await;
        let id = Uuid::now_v7();
        fixture.seed(id, "vanished").await;
        fixture.source.replace(Vec::new());

        let run = fixture.start().await;
        assert!(matches!(fixture.run(run).await, JobOutcome::Done));

        assert_eq!(fixture.document(id).await, None);
    }

    #[tokio::test]
    async fn a_document_with_a_nul_character_does_not_stop_a_reindex() {
        let fixture = Fixture::new().await;
        let plain = Uuid::now_v7();
        let nul = Uuid::now_v7();
        let mut broken = note(nul, 1, "Mietvertrag.txt");
        broken.body = "M\0i\0e\0t\0e".to_owned();
        fixture
            .source
            .replace(vec![note(plain, 1, "plain"), broken]);

        let run = fixture.start().await;
        assert!(matches!(fixture.run(run).await, JobOutcome::Done));

        assert_eq!(fixture.document(plain).await.unwrap().0, "plain");
        assert_eq!(fixture.document(nul).await.unwrap().0, "Mietvertrag.txt");
    }

    /// A person's read of the settings row is held, as a batch of the index drain holds it,
    /// while two runs of different types reach their last step. Each used to read the row
    /// shared and then ask for it exclusively, so each waited for the other's share.
    #[tokio::test]
    async fn runs_of_two_types_finishing_together_do_not_deadlock() {
        let fixture = Fixture::new().await;
        let notes = fixture.queue_run("notes/note").await;
        let folders = fixture.queue_run("notes/folder").await;
        let mut reader = fixture.household_tx().await;
        fixture.service.generation(&mut reader).await.unwrap();

        let first = fixture.spawn_run(notes);
        let second = fixture.spawn_run(folders);
        fixture.two_wait_for_the_settings_row().await;
        reader.commit().await.unwrap();

        let finished = tokio::time::timeout(std::time::Duration::from_secs(30), async {
            (first.await.unwrap(), second.await.unwrap())
        })
        .await
        .expect("the runs never finished");
        assert!(matches!(finished, (JobOutcome::Done, JobOutcome::Done)));
    }

    #[tokio::test]
    async fn starting_a_run_takes_one_connection_at_a_time() {
        let fixture = Fixture::new().await;
        let db = fixture.db.db().clone();
        fixture.enabled.read_from(db.clone());
        let admin = fixture.admin();
        let mut busy = Vec::new();
        while let Ok(tx) =
            tokio::time::timeout(std::time::Duration::from_secs(1), db.instance_tx()).await
        {
            busy.push(tx.unwrap());
        }
        busy.pop();

        let kind = Some("notes/note");
        let run = fixture.service.start_reindex(&admin, kind).await.unwrap();

        assert_eq!(run.state, "queued");
    }

    #[tokio::test]
    async fn a_person_can_start_a_run_beside_one_of_the_core() {
        let fixture = Fixture::new().await;
        let id = Uuid::now_v7();
        fixture.seed(id, "old").await;
        fixture.source.replace(vec![note(id, 2, "new")]);
        let gate = fixture.source.pause_first_page();
        let core = fixture.spawn_run(fixture.queue_run("notes/note").await);
        gate.entered.wait().await;

        let kind = Some("notes/note");
        let admin = fixture.admin();
        let own = fixture.service.start_reindex(&admin, kind).await.unwrap();
        assert_eq!(own.state, "queued");
        let second = fixture.service.start_reindex(&admin, kind).await;
        assert!(
            second
                .unwrap_err()
                .type_uri()
                .ends_with(REINDEX_IN_PROGRESS)
        );
        let own = own.id.parse().unwrap();
        assert!(matches!(fixture.run(own).await, JobOutcome::Done));
        gate.release.wait().await;
        assert!(matches!(core.await.unwrap(), JobOutcome::Done));

        assert_eq!(fixture.document(id).await.unwrap().0, "new");
        let mut tx = fixture.household_tx().await;
        let states: Vec<String> =
            sqlx::query_scalar("SELECT state FROM core.search_reindex_runs ORDER BY id")
                .fetch_all(tx.conn())
                .await
                .unwrap();
        assert_eq!(states, ["completed", "completed"]);
    }

    /// Before `core.search-run`, a person's run was a job of the other kind.
    #[tokio::test]
    async fn a_run_queued_by_an_older_server_still_ends() {
        let fixture = Fixture::new().await;
        let run = fixture.start().await;
        let mut tx = fixture.household_tx().await;
        let kinds: Vec<String> = sqlx::query_scalar("SELECT kind FROM core.jobs")
            .fetch_all(tx.conn())
            .await
            .unwrap();
        drop(tx);
        assert_eq!(kinds, [RUN_JOB]);

        // `run` hands it to the handler as a job of the older kind.
        assert!(matches!(fixture.run(run).await, JobOutcome::Done));
    }

    #[tokio::test]
    async fn emits_completed_event() {
        let fixture = Fixture::new().await;
        let run = fixture.start().await;
        assert!(matches!(fixture.run(run).await, JobOutcome::Done));

        let mut tx = stube_db::ModuleTxSource::core(fixture.db.db().clone())
            .begin(&TxScope::for_job(fixture.household, "test"))
            .await
            .unwrap();
        let events: Vec<(String, String)> = sqlx::query_as(
            "SELECT type, subject FROM core.events \
             WHERE household_id = $1 AND type = $2 ORDER BY created_at",
        )
        .bind(fixture.household)
        .bind(REINDEX_COMPLETED)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(
            events,
            [(
                REINDEX_COMPLETED.to_owned(),
                stube_sdk::GlobalId::from_parts(
                    stube_sdk::CORE_ID,
                    "household",
                    fixture.household.uuid()
                )
                .unwrap()
                .to_string(),
            )]
        );
    }
}
