//! Deleted contacts, kept for 30 days so that a person can bring one back.
//!
//! A kept row is separate from `cards`, so no read of the live contacts has to skip it. Its
//! book goes with the foreign key, and the deletion subscriber hides older rows from people
//! who could not see an added book when the contact was deleted.

use crate::{
    Place,
    books::ADDED,
    storage::{MOST_CARDS, database_error},
};
use std::sync::{Arc, OnceLock};
use stube_sdk::{
    BoxFuture, Contributions, ModuleCtx, Problem, TxScope,
    collections::added::{DeletionTable, Deletions},
    db::sqlx::{self, types::Json},
    jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob},
    scope::HouseholdTx,
};
use stube_vcard::same_lines;
use uuid::Uuid;

/// Who saw a contact that was deleted from an added book.
pub(crate) const DELETIONS: Deletions = Deletions::new(
    "contacts.deletions",
    ADDED,
    &[DeletionTable {
        table: "kept_cards",
        collection: "book_id",
        time: "kept_at",
        people: "seen_by",
    }],
);

const PURGE: &str = "contacts.purge-deleted";
/// How many rows one purge transaction removes.
const BATCH: u64 = 500;
/// How many earlier versions of one contact a book keeps.
const MOST_REPLACED: i64 = 20;

/// Why a contact is in the kept table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reason {
    /// The contact was removed from the book.
    Deleted,
    /// A write or restore replaced this earlier version.
    Replaced,
}

impl Reason {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Deleted => "deleted",
            Self::Replaced => "replaced",
        }
    }
}

/// The contact as it was before it was removed, with the revision of the removal.
pub(crate) struct DeletedCard {
    pub(crate) id: Option<Uuid>,
    pub(crate) href: String,
    pub(crate) uid: String,
    pub(crate) payload: String,
    pub(crate) summary: Option<Json<serde_json::Value>>,
    pub(crate) revision: i64,
}

/// Keeps a deleted contact or a replaced version beside its book and leaves the oldest rows
/// out once a limit is reached. Returns the contact's ID and the revision for search.
///
/// # Errors
/// Propagates database and authorization failures, which roll the change back.
pub(crate) async fn keep(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    place: Place,
    reason: Reason,
    card: DeletedCard,
) -> Result<(Option<Uuid>, i64), Problem> {
    let seen_by = DELETIONS.seen_by(ctx, tx, place.column()).await?;
    let id = card.id;
    let revision = card.revision;
    sqlx::query(
        "INSERT INTO kept_cards
           (household_id,id,book_id,card_id,href,uid,payload,summary,revision,reason,seen_by)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(tx.household().uuid())
    .bind(Uuid::now_v7())
    .bind(place.column())
    .bind(id)
    .bind(&card.href)
    .bind(&card.uid)
    .bind(&card.payload)
    .bind(&card.summary)
    .bind(revision)
    .bind(reason.as_str())
    .bind(seen_by)
    .execute(tx.conn())
    .await
    .map_err(database_error)?;
    limit_book(tx, place).await?;
    if reason == Reason::Replaced {
        limit_replaced(tx, place, &card.uid).await?;
    }
    Ok((id, revision))
}

/// The newest deletion of a contact in one book that `caller` could restore, as its text.
///
/// # Errors
/// Fails on a database error.
pub(crate) async fn last_deleted(
    tx: &mut HouseholdTx,
    place: Place,
    caller: Uuid,
    uid: &str,
) -> Result<Option<String>, Problem> {
    sqlx::query_scalar(
        "SELECT payload FROM kept_cards
         WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2
           AND uid=$3 AND reason='deleted'
           AND kept_at > now() - interval '30 days'
           AND (seen_by IS NULL OR $4 = ANY(seen_by))
         ORDER BY id DESC LIMIT 1",
    )
    .bind(tx.household().uuid())
    .bind(place.column())
    .bind(uid)
    .bind(caller)
    .fetch_optional(tx.conn())
    .await
    .map_err(database_error)
}

/// Turns what was deleted of a contact into earlier versions of it, now that it is in the
/// book again as `live`. A list leaves out a deletion whose contact is there, so nobody could
/// restore it. A deletion that says the same stays left out. Looks at the newest
/// [`MOST_REPLACED`], and `SKIP LOCKED` is for the same reason as in [`limit_book`].
///
/// # Errors
/// Fails on a database error.
pub(crate) async fn returned(
    tx: &mut HouseholdTx,
    place: Place,
    uid: &str,
    live: &str,
) -> Result<(), Problem> {
    let household = tx.household().uuid();
    let deleted: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id,payload FROM kept_cards
         WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2
           AND uid=$3 AND reason='deleted'
         ORDER BY id DESC LIMIT $4
         FOR UPDATE SKIP LOCKED",
    )
    .bind(household)
    .bind(place.column())
    .bind(uid)
    .bind(MOST_REPLACED)
    .fetch_all(tx.conn())
    .await
    .map_err(database_error)?;
    if deleted.is_empty() {
        return Ok(());
    }
    let differs = |(_, payload): &(Uuid, String)| !same_lines(payload, live);
    let earlier: Vec<Uuid> = deleted
        .into_iter()
        .filter(differs)
        .map(|(id, _)| id)
        .collect();
    if earlier.is_empty() {
        return Ok(());
    }
    sqlx::query("UPDATE kept_cards SET reason='replaced' WHERE household_id=$1 AND id=ANY($2)")
        .bind(household)
        .bind(&earlier)
        .execute(tx.conn())
        .await
        .map_err(database_error)?;
    limit_replaced(tx, place, uid).await
}

/// Drops the oldest rows above [`MOST_CARDS`] in one book.
///
/// `Deletions::hide` updates kept rows in no fixed order, so waiting for two of them could
/// deadlock. `SKIP LOCKED` leaves a row that someone else holds to the next deletion. The rows
/// that stay are counted without a lock, because `FOR UPDATE` also locks what `OFFSET` skips.
async fn limit_book(tx: &mut HouseholdTx, place: Place) -> Result<(), Problem> {
    let household = tx.household().uuid();
    sqlx::query(
        "DELETE FROM kept_cards
         WHERE household_id=$1 AND id IN (
           SELECT id FROM kept_cards
           WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2 AND id <= (
             SELECT id FROM kept_cards
             WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2
             ORDER BY id DESC
             OFFSET $3 LIMIT 1
           )
           FOR UPDATE SKIP LOCKED
         )",
    )
    .bind(household)
    .bind(place.column())
    .bind(MOST_CARDS)
    .execute(tx.conn())
    .await
    .map_err(database_error)?;
    Ok(())
}

/// Drops the oldest replaced versions above [`MOST_REPLACED`] for one contact in one book.
/// The rows that stay are counted without a lock; candidates are locked with `SKIP LOCKED` for
/// the same reason as [`limit_book`].
async fn limit_replaced(tx: &mut HouseholdTx, place: Place, uid: &str) -> Result<(), Problem> {
    let household = tx.household().uuid();
    sqlx::query(
        "DELETE FROM kept_cards
         WHERE household_id=$1 AND reason='replaced' AND uid=$4 AND id IN (
           SELECT id FROM kept_cards
           WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2
             AND reason='replaced' AND uid=$4 AND id <= (
               SELECT id FROM kept_cards
               WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2
                 AND reason='replaced' AND uid=$4
               ORDER BY id DESC
               OFFSET $3 LIMIT 1
             )
           FOR UPDATE SKIP LOCKED
         )",
    )
    .bind(household)
    .bind(place.column())
    .bind(MOST_REPLACED)
    .bind(uid)
    .execute(tx.conn())
    .await
    .map_err(database_error)?;
    Ok(())
}

/// Adds the subscriber that hides older rows from people whose access ended and the daily job
/// that removes rows older than 30 days.
pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    DELETIONS.contribute(contributions, context.clone());
    contributions.add(JobKind::new(PURGE, Arc::new(Purge(context))).max_attempts(5));
    // No other daily job runs at minute 37 of hour 4.
    contributions.add(RecurringJob::new(PURGE, PURGE, "37 4 * * *").per_household());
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
                    tracing::warn!(?problem, "contacts.purge-deleted failed");
                    retry("purge")
                }
            }
        })
    }
}

/// Removes the household's kept contacts older than 30 days, a bounded batch per transaction.
async fn purge(ctx: &ModuleCtx, scope: &TxScope) -> Result<(), Problem> {
    loop {
        let mut tx = ctx.begin(scope).await?;
        let household = tx.household().uuid();
        // A row that the limit or `Deletions::hide` holds is skipped with `SKIP LOCKED`, so
        // this run never waits for one; the daily job removes it next time.
        let removed = sqlx::query(
            "DELETE FROM kept_cards
             WHERE household_id=$1 AND id IN (
               SELECT id FROM kept_cards
               WHERE household_id=$1 AND kept_at <= now() - interval '30 days'
               ORDER BY id
               LIMIT $2
               FOR UPDATE SKIP LOCKED
             )",
        )
        .bind(household)
        .bind(BATCH.cast_signed())
        .execute(tx.conn())
        .await
        .map_err(database_error)?
        .rows_affected();
        tx.commit().await?;
        if removed < BATCH {
            break;
        }
    }
    Ok(())
}
