//! Catching up with the objects of another module after a household had the caller's off.
//!
//! While a household has a module off, events of other modules pass it by. Turning it on again
//! replays the objects that exist, which says nothing about one that was trashed or deleted
//! meanwhile. So a module that keeps data about such objects asks their owner about every one,
//! once for each household that was there before the job, and again whenever the module is
//! turned on.
//!
//! An object missing from the replay is never taken as deleted. Only [`Presence::Gone`] deletes,
//! which [`Follow::follow`] does through the same code as the owner's event. When the owner
//! cannot answer, or a change fails, that object stays as it is and another run follows.
//!
//! A module needs the capabilities `Db`, `Blobs` and `Jobs`, declares the object type in its
//! `content_reads` and subscribes to its events. Its schema `m_<module>` needs this table, with
//! `core.enable_tenant_isolation`:
//!
//! ```sql
//! CREATE TABLE file_catch_up (
//!   household_id uuid PRIMARY KEY,
//!   run uuid NOT NULL,
//!   granted boolean NOT NULL DEFAULT true,
//!   after uuid,
//!   unsure boolean NOT NULL DEFAULT false,
//!   due_at timestamptz DEFAULT now());
//! ```

use std::sync::Arc;
use std::time::{Duration, Instant};

use uuid::Uuid;

use crate::content::Presence;
use crate::db::sqlx::{self, AssertSqlSafe};
use crate::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use crate::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobError, JobHandler, JobKind, JobOutcome, RecurringJob,
};
use crate::{BoxFuture, Contributions, GlobalId, HouseholdTx, ModuleCtx, TxScope};

const MODULE_ENABLED: &str = "dev.stube.core.module.enabled";

/// How many objects one step asks about.
const BATCH: usize = 200;

/// How long one job works before it hands on to the next.
const BUDGET: Duration = Duration::from_secs(20);

/// How often a step asks again about the objects it changed. An object restored while it was
/// being hidden sent an event that found nothing to do, so the last answer has to agree.
const ROUNDS: usize = 3;

/// An object of another module that the caller keeps data about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// What pages are ordered by.
    pub id: Uuid,
    /// The object; all of one run have one type.
    pub object: GlobalId,
    /// Whether the caller has it as trashed, or `None` when only [`Presence::Gone`] matters.
    pub trashed: Option<bool>,
}

/// What a module knows and does itself.
pub trait Follow: Send + Sync + 'static {
    /// The module's context, once it started.
    fn context(&self) -> Option<&ModuleCtx>;

    /// The next `limit` objects after `after`, in the order of [`Kept::id`]. With `granted` only
    /// those that the caller lets people reach who could not reach the object itself; they are
    /// asked about first. A module without any returns none.
    fn page<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        granted: bool,
        after: Option<Uuid>,
        limit: i64,
    ) -> BoxFuture<'a, Result<Vec<Kept>, ErrorCode>>;

    /// Hides or shows what depends on `object` as `trashed` says, or deletes it for `None`, as
    /// the owner's event would. An error undoes `tx`.
    fn follow<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        tx: &'a mut HouseholdTx,
        object: &'a GlobalId,
        trashed: Option<bool>,
    ) -> BoxFuture<'a, Result<(), ErrorCode>>;
}

/// The job of one module.
#[derive(Clone)]
pub struct CatchUp {
    module: &'static str,
    kind: &'static str,
    follow: Arc<dyn Follow>,
    batch: usize,
    budget: Duration,
}

impl std::fmt::Debug for CatchUp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CatchUp")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// Where a run is.
#[derive(sqlx::FromRow)]
struct Place {
    run: Uuid,
    granted: bool,
    after: Option<Uuid>,
}

fn code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}

impl CatchUp {
    /// The catch-up of `module`, whose job is `kind`.
    ///
    /// # Panics
    ///
    /// When `module` is not a module ID of lower-case letters.
    #[must_use]
    pub fn new(module: &'static str, kind: &'static str, follow: Arc<dyn Follow>) -> Self {
        let plain = |byte: u8| byte.is_ascii_lowercase();
        assert!(module.bytes().all(plain), "the ID is part of statements");
        Self {
            module,
            kind,
            follow,
            batch: BATCH,
            budget: BUDGET,
        }
    }

    /// With other limits: objects per step, and how long one job works.
    #[must_use]
    pub fn limits(mut self, batch: usize, budget: Duration) -> Self {
        self.batch = batch;
        self.budget = budget;
        self
    }

    /// Adds the job, its schedule and [`Self::turned_on`].
    pub fn contribute(self, contributions: &mut Contributions) {
        contributions.add(self.turned_on());
        // Starts the first run of a household, and carries on one that broke off. Once a run is
        // done, this reads one row.
        contributions.add(RecurringJob::new(self.kind, self.kind, "*/5 * * * *").per_household());
        // Not on a queue of the module, where a backup's work would hold it up.
        contributions.add(
            JobKind::new(self.kind, Arc::new(self))
                .priority(1)
                .lease(Duration::from_secs(300))
                .max_attempts(5),
        );
    }

    /// Starts a new run when a household turned the module on.
    #[must_use]
    pub fn turned_on(&self) -> EventSubscriber {
        EventSubscriber::new(self.kind, [MODULE_ENABLED], Arc::new(self.clone()))
    }

    /// Works on the household's run until it is done or the time is up; then another job
    /// follows. Does nothing when no run is due.
    ///
    /// # Errors
    ///
    /// The database or another service is not there. The run continues where it was.
    pub async fn work(&self, scope: &TxScope) -> Result<(), ErrorCode> {
        let ctx = self.context()?;
        let started = Instant::now();
        while self.step(ctx, scope).await? {
            if started.elapsed() >= self.budget {
                let mut tx = begin(ctx, scope).await?;
                self.enqueue(ctx, &mut tx).await?;
                return commit(tx).await;
            }
        }
        Ok(())
    }

    fn context(&self) -> Result<&ModuleCtx, ErrorCode> {
        self.follow.context().ok_or_else(|| code("not-ready"))
    }

    fn sql(&self, statement: &str) -> AssertSqlSafe<String> {
        let table = format!("m_{}.file_catch_up", self.module);
        AssertSqlSafe(statement.replace("{table}", &table))
    }

    fn storage(&self, error: &sqlx::Error) -> ErrorCode {
        tracing::warn!(kind = self.kind, %error, "the state of a catch-up is not there");
        code("database")
    }

    async fn enqueue(&self, ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<(), ErrorCode> {
        let request = EnqueueRequest::new(self.kind, "{}").dedup_key("household");
        let jobs = ctx.jobs().map_err(|_| code("jobs-unavailable"))?;
        match jobs.enqueue(tx, request).await {
            Ok(_) | Err(JobError::ModuleDisabled) => Ok(()),
            Err(_) => Err(code("catch-up-enqueue")),
        }
    }

    /// Settles the next objects of the household's run; `false` when no run is due.
    async fn step(&self, ctx: &ModuleCtx, scope: &TxScope) -> Result<bool, ErrorCode> {
        let limit = i64::try_from(self.batch).unwrap_or(i64::MAX);
        let mut tx = begin(ctx, scope).await?;
        let place = self.place(&mut tx).await;
        let Some(place) = place.map_err(|error| self.storage(&error))? else {
            commit(tx).await?;
            return Ok(false);
        };
        let page = self.follow.page(&mut tx, place.granted, place.after, limit);
        let kept = page.await?;
        commit(tx).await?;

        let last = (kept.len() == self.batch)
            .then(|| kept.last().map(|kept| kept.id))
            .flatten();
        let sure = self.settle(ctx, scope, kept).await?;

        let mut tx = begin(ctx, scope).await?;
        let moved = self.advance(&mut tx, &place, last, sure).await;
        moved.map_err(|error| self.storage(&error))?;
        commit(tx).await?;
        Ok(true)
    }

    async fn place(&self, tx: &mut HouseholdTx) -> Result<Option<Place>, sqlx::Error> {
        sqlx::query(self.sql(
            "INSERT INTO {table} (household_id, run) \
             VALUES (core.current_household(), $1) ON CONFLICT DO NOTHING",
        ))
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await?;
        sqlx::query_as(self.sql(
            "SELECT run, granted, after FROM {table} \
             WHERE household_id = core.current_household() AND due_at <= now()",
        ))
        .fetch_optional(tx.conn())
        .await
    }

    /// Brings `kept` in line with their objects, each change in a transaction of its own as an
    /// event's would be. `false` when some of them have to be asked about again.
    async fn settle(
        &self,
        ctx: &ModuleCtx,
        scope: &TxScope,
        mut kept: Vec<Kept>,
    ) -> Result<bool, ErrorCode> {
        let content = ctx.content().map_err(|_| code("content-unavailable"))?;
        let mut sure = true;
        for _ in 0..ROUNDS {
            if kept.is_empty() {
                break;
            }
            let objects: Vec<GlobalId> = kept.iter().map(|kept| kept.object.clone()).collect();
            let answers = match content.presence(scope, &objects).await {
                Ok(answers) => answers,
                Err(problem) => {
                    tracing::warn!(kind = self.kind, ?problem, "a catch-up got no answer");
                    return Ok(false);
                }
            };
            let mut changed = Vec::new();
            for (kept, answer) in kept.into_iter().zip(answers) {
                let trashed = match answer {
                    Presence::Gone => None,
                    Presence::Trashed => Some(true),
                    Presence::Present => Some(false),
                    Presence::Unknown => {
                        sure = false;
                        continue;
                    }
                };
                if trashed.is_some() && (kept.trashed.is_none() || kept.trashed == trashed) {
                    continue;
                }
                let tx = begin(ctx, scope).await?;
                // One object that fails must not hold up those after it.
                if let Err(error) = self.change(ctx, scope, tx, &kept.object, trashed).await {
                    let id = kept.id;
                    tracing::warn!(kind = self.kind, %id, %error, "a catch-up left one as it is");
                    sure = false;
                } else if trashed.is_some() {
                    changed.push(Kept { trashed, ..kept });
                }
            }
            kept = changed;
        }
        Ok(sure && kept.is_empty())
    }

    async fn change(
        &self,
        ctx: &ModuleCtx,
        scope: &TxScope,
        mut tx: HouseholdTx,
        object: &GlobalId,
        trashed: Option<bool>,
    ) -> Result<(), ErrorCode> {
        let done = self.follow.follow(ctx, scope, &mut tx, object, trashed);
        done.await?;
        commit(tx).await
    }

    /// Moves the run behind the objects of a step. `last` is where the next step continues, or
    /// `None` when there were no more. Does nothing when another run started meanwhile.
    async fn advance(
        &self,
        tx: &mut HouseholdTx,
        place: &Place,
        last: Option<Uuid>,
        sure: bool,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(self.sql(
            "UPDATE {table} SET after = $4, \
               granted = CASE WHEN $4::uuid IS NULL THEN NOT granted ELSE granted END, \
               unsure = CASE WHEN $4::uuid IS NULL AND NOT granted THEN false \
                             ELSE unsure OR NOT $5 END, \
               due_at = CASE WHEN $4::uuid IS NOT NULL OR granted THEN due_at \
                             WHEN unsure OR NOT $5 THEN now() + interval '1 hour' END \
             WHERE household_id = core.current_household() AND run = $1 AND granted = $2 \
               AND after IS NOT DISTINCT FROM $3",
        ))
        .bind(place.run)
        .bind(place.granted)
        .bind(place.after)
        .bind(last)
        .bind(sure)
        .execute(tx.conn())
        .await?;
        Ok(())
    }
}

async fn begin(ctx: &ModuleCtx, scope: &TxScope) -> Result<HouseholdTx, ErrorCode> {
    ctx.begin(scope).await.map_err(|_| code("database"))
}

async fn commit(tx: HouseholdTx) -> Result<(), ErrorCode> {
    tx.commit().await.map_err(|_| code("database"))
}

impl JobHandler for CatchUp {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let catch_up = self.clone();
        Box::pin(async move {
            let Some(scope) = job.scope() else {
                return JobOutcome::Permanent {
                    code: code("wrong-scope"),
                };
            };
            match catch_up.work(&scope).await {
                Ok(()) => JobOutcome::Done,
                Err(code) => JobOutcome::Retry { after: None, code },
            }
        })
    }
}

impl EventHandler for CatchUp {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            if event.data["module"] != self.module {
                return Ok(());
            }
            let ctx = self.context()?;
            let tx = delivery.household_tx().ok_or_else(|| code("wrong-scope"))?;
            sqlx::query(self.sql(
                "INSERT INTO {table} (household_id, run) \
                 VALUES (core.current_household(), $1) \
                 ON CONFLICT (household_id) DO UPDATE SET run = excluded.run, granted = true, \
                   after = NULL, unsure = false, due_at = now()",
            ))
            .bind(Uuid::now_v7())
            .execute(tx.conn())
            .await
            .map_err(|error| self.storage(&error))?;
            self.enqueue(ctx, tx).await
        })
    }
}
