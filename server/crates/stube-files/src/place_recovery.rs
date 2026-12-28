//! One pass over a household's files that tells subscribers where a file is now (files design
//! D10). Folder events once named no old path, so a subscriber that keeps paths could not
//! follow a renamed folder. The pass publishes `file.moved` for every live file below a folder
//! that changed since it was created. It writes nothing to the file: its version, dates,
//! `ETag` and history stay as they are.

use std::sync::Arc;
use std::time::{Duration, Instant};

use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::{BoxFuture, Contributions, HouseholdTx, ModuleCtx, Problem};
use uuid::Uuid;

use crate::events::{self, FILE_MOVED, NodeData};
use crate::jobs::Slot;
use crate::tree::{Chain, MAX_DEPTH};

/// The subscriber. The backfill gives a new name one run over each household, a page of files
/// per transaction, and stores how far it came.
pub const SUBSCRIBER: &str = "files.place-recovery.v1";

/// How long a page waits for older transactions before the backfill reads it again. The page
/// keeps Files from being turned off for as long.
const SETTLE: Duration = Duration::from_secs(2);

pub(crate) fn contribute(contributions: &mut Contributions, slot: &Slot) {
    contributions.add(
        EventSubscriber::new(
            SUBSCRIBER,
            ["dev.stube.files.file.snapshot"],
            Arc::new(Places(Arc::clone(slot))),
        )
        .backfill(),
    );
}

#[derive(Debug)]
struct Places(Slot);

impl EventHandler for Places {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let ctx = self.0.get().ok_or_else(|| code("not-ready"))?;
            let tx = delivery.household_tx().ok_or_else(|| code("wrong-scope"))?;
            announce(ctx, tx, event.subject.uuid()).await
        })
    }
}

fn code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "the signature `map_err` calls"
)]
fn failed(problem: Problem) -> ErrorCode {
    tracing::warn!(?problem, "a file's place could not be announced");
    code("files-place")
}

/// Publishes where `file` is, if it is live and a folder above it changed.
///
/// # Errors
///
/// [`ErrorCode::NOT_SETTLED`] when older transactions do not end in time, so the backfill
/// reads the page again; `files-place` when the database or the events service fails.
pub async fn announce(ctx: &ModuleCtx, tx: &mut HouseholdTx, file: Uuid) -> Result<(), ErrorCode> {
    if !below_changed_folder(tx, file).await.map_err(failed)? {
        return Ok(());
    }
    if !settled(tx).await.map_err(failed)? {
        return Err(ErrorCode::NOT_SETTLED);
    }
    let is_live = Chain::load(tx, file)
        .await
        .map_err(failed)?
        .is_some_and(|chain| chain.is_live());
    if !is_live {
        return Ok(());
    }
    let data = NodeData::load(tx, file).await.map_err(failed)?;
    if !data.live {
        return Ok(());
    }
    events::publish(ctx, tx, None, &data, FILE_MOVED, &[])
        .await
        .map_err(failed)
}

/// Whether a folder between `file` and its space root is no longer at its first version.
async fn below_changed_folder(tx: &mut HouseholdTx, file: Uuid) -> Result<bool, Problem> {
    sqlx::query_scalar(
        "WITH RECURSIVE above AS ( \
           SELECT parent_id, 1::bigint AS version, 0 AS depth FROM m_files.nodes \
            WHERE household_id = core.current_household() AND id = $1 \
           UNION ALL \
           SELECT n.parent_id, n.version, a.depth + 1 FROM above a JOIN m_files.nodes n \
             ON n.household_id = core.current_household() AND n.id = a.parent_id \
            WHERE a.depth <= $2) \
         SELECT EXISTS (SELECT 1 FROM above WHERE parent_id IS NOT NULL AND version > 1)",
    )
    .bind(file)
    .bind(i32::try_from(MAX_DEPTH).unwrap_or(i32::MAX))
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// Waits until every transaction with a lower ID than this one has ended; `false` when one
/// is still open after [`SETTLE`].
///
/// Events are delivered in the order of these IDs, not of commits or locks. After the wait,
/// what is read here includes every change whose event comes before the one published here;
/// the event of any other change comes after it and has the last word. So no row needs a lock,
/// and the pass never holds up a writer or a mount scan.
async fn settled(tx: &mut HouseholdTx) -> Result<bool, Problem> {
    let started = Instant::now();
    loop {
        let settled: bool = sqlx::query_scalar(
            "SELECT pg_snapshot_xmin(pg_current_snapshot()) >= pg_current_xact_id()",
        )
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        if settled || started.elapsed() > SETTLE {
            return Ok(settled);
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
