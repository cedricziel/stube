//! Fills the range columns of events that were stored before the columns existed.
use crate::{database_error, range};
use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};
use stube_ical::Resource;
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, ModuleCtx, Problem, TxScope,
    db::sqlx,
    jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob},
};
use uuid::Uuid;

const KIND: &str = "calendar.index";
/// Few enough that people can save events in between.
const BATCH: i64 = 50;

pub(super) fn contribute(c: &mut Contributions, ctx: Arc<OnceLock<ModuleCtx>>) {
    c.add(JobKind::new(KIND, Arc::new(Index(ctx))).lease(Duration::from_secs(300)));
    c.add(RecurringJob::new(KIND, KIND, "23 3 * * *").per_household());
}

struct Index(Arc<OnceLock<ModuleCtx>>);

impl JobHandler for Index {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let ctx = self.0.clone();
        Box::pin(async move {
            let (Some(ctx), Some(scope)) = (ctx.get(), job.scope()) else {
                return retry();
            };
            match fill(ctx, &scope).await {
                Ok(()) => JobOutcome::Done,
                Err(_) => retry(),
            }
        })
    }
}

fn retry() -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: ErrorCode::new("calendar-index").unwrap_or(ErrorCode::PANICKED),
    }
}

pub(crate) async fn fill(ctx: &ModuleCtx, scope: &TxScope) -> Result<(), Problem> {
    loop {
        let mut tx = ctx.begin(scope).await?;
        let household = tx.household().uuid();
        let rows: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id,payload FROM events WHERE household_id=$1 AND NOT indexed
             ORDER BY id LIMIT $2 FOR UPDATE SKIP LOCKED",
        )
        .bind(household)
        .bind(BATCH)
        .fetch_all(tx.conn())
        .await
        .map_err(database_error)?;
        if rows.is_empty() {
            return tx.commit().await;
        }
        let ranges = tokio::task::spawn_blocking(move || {
            rows.into_iter()
                .map(|(id, source)| (id, range(Resource::parse(&source).and_then(|e| e.span()))))
                .collect::<Vec<_>>()
        })
        .await
        .map_err(|_| Problem::core(CoreProblem::Internal))?;
        for (id, (first, last)) in ranges {
            sqlx::query(
                "UPDATE events SET indexed=true,first_start=to_timestamp($3),
                        last_end=to_timestamp($4)
                 WHERE household_id=$1 AND id=$2",
            )
            .bind(household)
            .bind(id)
            .bind(first)
            .bind(last)
            .execute(tx.conn())
            .await
            .map_err(database_error)?;
        }
        tx.commit().await?;
    }
}
