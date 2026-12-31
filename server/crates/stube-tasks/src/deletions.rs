//! Deleting tasks so that it can be undone, and removing them for good later.
//!
//! A deleted row keeps a `deleted_at` mark, which every read skips, and the ID of the
//! deletion that made it. The ID stays after an undo, so undoing twice changes nothing.

use std::sync::{Arc, OnceLock};

use serde::Serialize;
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, GlobalId, HouseholdTx, ModuleCtx, Problem, TxScope,
    db::sqlx,
    events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber},
    jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob},
    time::OffsetDateTime,
};
use uuid::Uuid;

use crate::store::{ADDED, Store, failed};

const PURGE: &str = "tasks.purge-deleted";
const REMOVED: &str = "dev.stube.core.membership.removed";

/// The rows one purge transaction removes per table.
const BATCH: u64 = 500;

/// What a delete or a clear removed.
#[derive(Debug, Serialize)]
pub(super) struct Deletion {
    pub(super) deletion_id: Uuid,
    count: u64,
}

/// What an undo brought back.
#[derive(Debug, Serialize)]
pub(super) struct Restored {
    restored: u64,
}

/// The two tables that hold tasks.
#[derive(Debug, Clone, Copy)]
pub(super) enum Kind {
    Item,
    Chore,
}

impl Kind {
    /// What `lists.legacy` calls the original list of this kind.
    pub(super) const fn original(self) -> &'static str {
        match self {
            Self::Item => "shopping",
            Self::Chore => "chores",
        }
    }
}

/// Who else sees this deletion later: those who see an added list now.
async fn seen_by(
    ctx: &ModuleCtx,
    store: &mut Store,
    list: Option<Uuid>,
) -> Result<Option<Vec<Uuid>>, Problem> {
    if !list.is_some_and(|id| store.is_added(id)) {
        return Ok(None);
    }
    let people = store.audience(ctx, list).await?;
    Ok(Some(people.into_iter().collect()))
}

/// Deletes one task for the revision the member saw.
pub(super) async fn delete(
    ctx: &ModuleCtx,
    store: &mut Store,
    (kind, id): (Kind, Uuid),
    revision: i64,
) -> Result<Deletion, Problem> {
    let mark = match kind {
        Kind::Item => {
            "UPDATE shopping_items SET deleted_at=now(), deletion_id=$2, deletion_seen_by=$3,
             revision=core.next_version(revision), updated_at=now() WHERE id=$1"
        }
        Kind::Chore => {
            "UPDATE chores SET deleted_at=now(), deletion_id=$2, deletion_seen_by=$3,
             revision=core.next_version(revision), updated_at=now() WHERE id=$1"
        }
    };
    let task = store.task(kind, id).await?;
    if task.revision != revision {
        return Err(Problem::core(CoreProblem::Conflict));
    }
    let people = seen_by(ctx, store, task.list).await?;
    let deletion_id = Uuid::now_v7();
    sqlx::query(mark)
        .bind(id)
        .bind(deletion_id)
        .bind(people)
        .execute(store.tx.conn())
        .await
        .map_err(failed)?;
    Ok(Deletion {
        deletion_id,
        count: 1,
    })
}

/// Deletes every completed item of one list, `None` being the original Shopping list.
pub(super) async fn clear_completed(
    ctx: &ModuleCtx,
    store: &mut Store,
    list_id: Option<Uuid>,
) -> Result<Deletion, Problem> {
    let list_id = store.list_to_change(list_id, Kind::Item).await?;
    let people = seen_by(ctx, store, list_id).await?;
    let deletion_id = Uuid::now_v7();
    let count = sqlx::query(
        "UPDATE shopping_items SET deleted_at=now(), deletion_id=$1, deletion_seen_by=$3,
         revision=core.next_version(revision), updated_at=now()
         WHERE checked AND deleted_at IS NULL AND list_id IS NOT DISTINCT FROM $2",
    )
    .bind(deletion_id)
    .bind(list_id)
    .bind(people)
    .execute(store.tx.conn())
    .await
    .map_err(failed)?
    .rows_affected();
    Ok(Deletion { deletion_id, count })
}

/// Brings back what one deletion removed, for 30 days.
pub(super) async fn restore(store: &mut Store, deletion_id: Uuid) -> Result<Restored, Problem> {
    store.deletion(deletion_id).await?;
    let tx = &mut store.tx;
    crate::lists::revive(tx, deletion_id).await?;
    let mut restored = 0;
    for sql in [
        "UPDATE shopping_items SET deleted_at=NULL, revision=core.next_version(revision),
         updated_at=now() WHERE deletion_id=$1 AND deleted_at > now() - interval '30 days'",
        "UPDATE chores SET deleted_at=NULL, revision=core.next_version(revision),
         updated_at=now() WHERE deletion_id=$1 AND deleted_at > now() - interval '30 days'",
    ] {
        restored += sqlx::query(sql)
            .bind(deletion_id)
            .execute(tx.conn())
            .await
            .map_err(failed)?
            .rows_affected();
    }
    Ok(Restored { restored })
}

pub(super) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    let types = [
        "dev.stube.core.share.created",
        "dev.stube.core.share.updated",
        "dev.stube.core.share.deleted",
        "dev.stube.core.share.left",
        REMOVED,
    ];
    let shares = Arc::new(Shares(context.clone()));
    contributions.add(EventSubscriber::new("tasks.deletions", types, shares));
    contributions.add(JobKind::new(PURGE, Arc::new(Purge(context))).max_attempts(5));
    contributions.add(RecurringJob::new(PURGE, PURGE, "23 4 * * *").per_household());
}

/// Hides what was deleted before from people whose access ended, also when it is given back.
struct Shares(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for Shares {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let code = |code| ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED);
            let named = |field| event.data[field].as_str()?.parse::<GlobalId>().ok();
            if event.type_ == REMOVED {
                let account = named("account").ok_or_else(|| code("account"))?;
                let tx = delivery.household_tx().ok_or_else(|| code("wrong-scope"))?;
                let done = forget(tx, account.uuid(), event.time).await;
                return done.map_err(|_| code("deletions"));
            }
            let object = named("object");
            let Some(list) =
                object.filter(|id| id.module() == "tasks" && id.type_name() == ADDED.name())
            else {
                return Ok(());
            };
            let ctx = self.0.get().ok_or_else(|| code("not-ready"))?;
            let tx = delivery.household_tx().ok_or_else(|| code("wrong-scope"))?;
            // An expired share ends without an event, so a new one counts, too.
            let gained = event.data["newly_viewing"].as_array().into_iter().flatten();
            let gained: Vec<Uuid> = gained
                .filter_map(|who| who.as_str()?.rsplit(':').next()?.parse().ok())
                .collect();
            hide(ctx, tx, list.uuid(), &gained, event.time)
                .await
                .map_err(|_| code("deletions"))
        })
    }
}

async fn hide(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    list: Uuid,
    gained: &[Uuid],
    time: OffsetDateTime,
) -> Result<(), Problem> {
    let mut people = ADDED.audience(ctx, tx, list).await?.accounts;
    people.retain(|person| !gained.contains(person));
    for sql in [
        "UPDATE shopping_items SET deletion_seen_by=ARRAY(
             SELECT person FROM unnest(deletion_seen_by) AS person WHERE person=ANY($2))
         WHERE list_id=$1 AND deleted_at<$3 AND NOT deletion_seen_by<@$2",
        "UPDATE chores SET deletion_seen_by=ARRAY(
             SELECT person FROM unnest(deletion_seen_by) AS person WHERE person=ANY($2))
         WHERE list_id=$1 AND deleted_at<$3 AND NOT deletion_seen_by<@$2",
    ] {
        sqlx::query(sql)
            .bind(list)
            .bind(&people)
            .bind(time)
            .execute(tx.conn())
            .await
            .map_err(failed)?;
    }
    Ok(())
}

/// Someone who left finds nothing older when they come back. The owner of a list sees what is
/// deleted in it without being named.
async fn forget(tx: &mut HouseholdTx, who: Uuid, time: OffsetDateTime) -> Result<(), Problem> {
    for sql in [
        "UPDATE shopping_items SET deletion_seen_by=array_remove(deletion_seen_by,$1)
         WHERE $1=ANY(deletion_seen_by) AND deleted_at<$2",
        "UPDATE chores SET deletion_seen_by=array_remove(deletion_seen_by,$1)
         WHERE $1=ANY(deletion_seen_by) AND deleted_at<$2",
    ] {
        let done = sqlx::query(sql).bind(who).bind(time).execute(tx.conn());
        done.await.map_err(failed)?;
    }
    Ok(())
}

struct Purge(Arc<OnceLock<ModuleCtx>>);

impl JobHandler for Purge {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.0.clone();
        Box::pin(async move {
            let code = |code| ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED);
            let retry = |reason| JobOutcome::Retry {
                after: None,
                code: code(reason),
            };
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            let Some(scope) = job.scope() else {
                return JobOutcome::Permanent {
                    code: code("wrong-scope"),
                };
            };
            match purge(ctx, &scope).await {
                Ok(()) => JobOutcome::Done,
                Err(problem) => {
                    tracing::warn!(?problem, "tasks.purge-deleted failed");
                    retry("purge")
                }
            }
        })
    }
}

/// Removes the household's expired deletions, a bounded batch per transaction.
async fn purge(ctx: &ModuleCtx, scope: &TxScope) -> Result<(), Problem> {
    for sql in [
        "DELETE FROM shopping_items WHERE id IN (SELECT id FROM shopping_items
         WHERE deleted_at <= now() - interval '30 days' LIMIT $1)",
        "DELETE FROM chores WHERE id IN (SELECT id FROM chores
         WHERE deleted_at <= now() - interval '30 days' LIMIT $1)",
        "DELETE FROM lists WHERE id IN (SELECT id FROM household_lists AS old
         WHERE deleted_at <= now() - interval '30 days'
         AND NOT EXISTS (SELECT 1 FROM shopping_items WHERE list_id=old.id)
         AND NOT EXISTS (SELECT 1 FROM chores WHERE list_id=old.id) LIMIT $1)",
    ] {
        loop {
            let mut tx = ctx.begin(scope).await?;
            let removed = sqlx::query(sql)
                .bind(BATCH.cast_signed())
                .execute(tx.conn())
                .await
                .map_err(failed)?
                .rows_affected();
            tx.commit().await?;
            if removed < BATCH {
                break;
            }
        }
    }
    Ok(())
}
