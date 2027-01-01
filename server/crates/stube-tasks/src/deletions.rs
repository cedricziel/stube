//! Deleting tasks so that it can be undone, and removing them for good later.
//!
//! A deleted row keeps a `deleted_at` mark, which every read skips, and the ID of the
//! deletion that made it. The ID stays after an undo, so undoing twice changes nothing.

use std::sync::{Arc, OnceLock};

use serde::Serialize;
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, ModuleCtx, Problem, TxScope,
    collections::added::{DeletionTable, Deletions},
    db::sqlx,
    jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob},
};
use uuid::Uuid;

use crate::store::{ADDED, Store, failed};

const PURGE: &str = "tasks.purge-deleted";

/// Who saw a deletion in an added list, kept in the tasks' tables.
const DELETIONS: Deletions = Deletions::new(
    "tasks.deletions",
    ADDED,
    &[
        DeletionTable {
            table: "shopping_items",
            collection: "list_id",
            time: "deleted_at",
            people: "deletion_seen_by",
        },
        DeletionTable {
            table: "chores",
            collection: "list_id",
            time: "deleted_at",
            people: "deletion_seen_by",
        },
    ],
);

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
    let people = DELETIONS.seen_by(ctx, &mut store.tx, task.list).await?;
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
    let people = DELETIONS.seen_by(ctx, &mut store.tx, list_id).await?;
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
    DELETIONS.contribute(contributions, context.clone());
    contributions.add(JobKind::new(PURGE, Arc::new(Purge(context))).max_attempts(5));
    contributions.add(RecurringJob::new(PURGE, PURGE, "23 4 * * *").per_household());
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
