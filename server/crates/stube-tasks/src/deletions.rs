//! Deleting tasks so that it can be undone.
//!
//! A deleted row keeps a `deleted_at` mark, which every read skips, and the ID of the
//! deletion that made it. The ID stays after an undo, so undoing twice changes nothing.

use serde::Serialize;
use stube_sdk::{CoreProblem, HouseholdTx, Problem, db::sqlx};
use uuid::Uuid;

/// What a delete removed.
#[derive(Debug, Serialize)]
pub(super) struct Deletion {
    deletion_id: Uuid,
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

#[expect(clippy::needless_pass_by_value, reason = "passed to map_err")]
fn failed(error: sqlx::Error) -> Problem {
    Problem::internal(&error)
}

/// Deletes one task for the revision the member saw.
pub(super) async fn delete(
    tx: &mut HouseholdTx,
    kind: Kind,
    id: Uuid,
    revision: i64,
) -> Result<Deletion, Problem> {
    let (read, mark) = match kind {
        Kind::Item => (
            "SELECT revision FROM shopping_items WHERE id=$1 AND deleted_at IS NULL FOR UPDATE",
            "UPDATE shopping_items SET deleted_at=now(), deletion_id=$2,
             revision=core.next_version(revision), updated_at=now() WHERE id=$1",
        ),
        Kind::Chore => (
            "SELECT revision FROM chores WHERE id=$1 AND deleted_at IS NULL FOR UPDATE",
            "UPDATE chores SET deleted_at=now(), deletion_id=$2,
             revision=core.next_version(revision), updated_at=now() WHERE id=$1",
        ),
    };
    let current: i64 = sqlx::query_scalar(read)
        .bind(id)
        .fetch_optional(tx.conn())
        .await
        .map_err(failed)?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    if current != revision {
        return Err(Problem::core(CoreProblem::Conflict));
    }
    let deletion_id = Uuid::now_v7();
    sqlx::query(mark)
        .bind(id)
        .bind(deletion_id)
        .execute(tx.conn())
        .await
        .map_err(failed)?;
    Ok(Deletion {
        deletion_id,
        count: 1,
    })
}

/// Brings back what one deletion removed, for 30 days.
pub(super) async fn restore(tx: &mut HouseholdTx, deletion_id: Uuid) -> Result<Restored, Problem> {
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM shopping_items WHERE deletion_id=$1
             AND (deleted_at IS NULL OR deleted_at > now() - interval '30 days'))
         OR EXISTS (SELECT 1 FROM chores WHERE deletion_id=$1
             AND (deleted_at IS NULL OR deleted_at > now() - interval '30 days'))",
    )
    .bind(deletion_id)
    .fetch_one(tx.conn())
    .await
    .map_err(failed)?;
    if !known {
        return Err(Problem::core(CoreProblem::NotFound));
    }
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
