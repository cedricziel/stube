//! What the notes say about each other (notes-app D5): the job that reads `[[links]]` and
//! `#tags` out of Markdown files into `note_marks`.
//!
//! A note's name and words never reach a log, an event or an error.

use std::collections::{BTreeSet, HashMap};
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{FutureExt as _, StreamExt as _};
use stube_sdk::authz::MAX_BATCH;
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobKind, JobOutcome, JobPayload, RecurringJob, typed_handler,
};
use stube_sdk::{
    BlobHash, BoxFuture, ByteRange, Contributions, GlobalId, HouseholdTx, ModuleCtx, Problem,
    TxScope,
};
use uuid::Uuid;

use crate::jobs::Slot;
use crate::names::name_key;
use crate::note_marks;
use crate::pdf_text::{InvalidHash, error_code};
use crate::tree::Chain;

/// The job that reads the notes of one household which have no current marks.
pub const JOB: &str = "files.note-index";

/// Raise it when [`note_marks::read`] finds something else in the same text: every note is
/// read again and keeps its old marks until then.
const RULES: i16 = 2;
/// The notes one run reads at most, and how long it goes on starting them.
const RUN: Budget = Budget {
    notes: 200,
    time: Duration::from_secs(30),
    rules: RULES,
};
/// A longer note has no marks.
const MAX_BYTES: usize = 1024 * 1024;
/// The longest link or tag kept, as the table checks.
const MAX_TEXT: usize = 1000;
/// How long a note waits that could not be read, or that is in a dot folder.
const RETRY_AFTER: Duration = Duration::from_secs(60 * 60);

/// SQL: from the notes `n` whose marks are not those of their content, by the rules `$1`.
macro_rules! stale {
    () => {
        concat!(
            " FROM m_files.nodes n LEFT JOIN m_files.note_index i \
               ON i.household_id = n.household_id AND i.note_id = n.id \
             WHERE n.household_id = core.current_household() AND n.kind = 'file' \
               AND n.origin = 'managed' AND ",
            crate::history::markdown!(),
            " AND n.blob_hash IS NOT NULL AND NOT n.purging \
               AND n.guarded_version IS DISTINCT FROM 0 \
               AND (i.note_id IS NULL OR i.content_version <> n.content_version \
                    OR i.rules < $1 OR i.retry_after <= clock_timestamp()) "
        )
    };
}

/// How much one run does.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Budget {
    pub(crate) notes: usize,
    pub(crate) time: Duration,
    /// Notes read by older rules than these are read again.
    pub(crate) rules: i16,
}

/// A note and the content it has.
#[derive(sqlx::FromRow)]
pub(crate) struct Stored {
    pub(crate) id: Uuid,
    pub(crate) content_version: i64,
    blob_hash: Vec<u8>,
    pub(crate) size: i64,
}

/// Reads notes until none is left or the run is over; `true` when some are left, also one that
/// was saved while it was read.
pub(crate) async fn run(ctx: &ModuleCtx, scope: &TxScope, budget: Budget) -> Result<bool, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let notes: Vec<Stored> = sqlx::query_as(concat!(
        "SELECT n.id, n.content_version, n.blob_hash, n.size",
        stale!(),
        "ORDER BY n.modified_at DESC LIMIT $2"
    ))
    .bind(budget.rules)
    .bind(i64::try_from(budget.notes + 1).unwrap_or(i64::MAX))
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let mut chains = HashMap::new();
    for notes in notes.chunks(MAX_BATCH) {
        let ids: Vec<Uuid> = notes.iter().map(|note| note.id).collect();
        chains.extend(Chain::load_many(&mut tx, &ids).await?);
    }
    tx.commit().await?;
    let started = Instant::now();
    let mut left = notes.len();
    for note in notes.iter().take(budget.notes) {
        if started.elapsed() >= budget.time {
            break;
        }
        let hidden = chains.get(&note.id).is_none_or(hidden);
        let mut current = true;
        let read = ended(async {
            let text = if hidden {
                Some(String::new())
            } else {
                content(ctx, scope, note).await?
            };
            let again = hidden || text.is_none();
            current = store(ctx, scope, note, text.as_deref(), again).await?;
            Ok(())
        });
        // One bad note must not keep the older ones from being read. Without a database this
        // fails too, and the job is tried again.
        if !read.await {
            current = store(ctx, scope, note, None, true).await?;
        }
        left -= usize::from(current);
    }
    Ok(left > 0)
}

/// Whether `work` came to its end, without an error or a panic.
async fn ended(work: impl Future<Output = Result<(), Problem>>) -> bool {
    match AssertUnwindSafe(work).catch_unwind().await {
        Ok(Ok(())) => return true,
        Ok(Err(problem)) => tracing::warn!(problem = ?problem, "A note could not be read"),
        Err(_) => tracing::warn!("Reading a note panicked"),
    }
    false
}

/// Settings and rubbish of other programs are not read. A move can take a note out of them,
/// so the job looks at it again.
fn hidden(chain: &Chain) -> bool {
    chain.nodes()[..chain.depth()]
        .iter()
        .any(|node| node.name.starts_with('.'))
}

/// The text of a note, empty when it is too long or no text. `None` when the storage could
/// not give it or the upload is not settled.
pub(crate) async fn content(
    ctx: &ModuleCtx,
    scope: &TxScope,
    note: &Stored,
) -> Result<Option<String>, Problem> {
    let long = |size: u64| size > MAX_BYTES as u64;
    if long(note.size.unsigned_abs()) {
        return Ok(Some(String::new()));
    }
    let hash: [u8; 32] = note
        .blob_hash
        .as_slice()
        .try_into()
        .map_err(|_| Problem::internal(&InvalidHash))?;
    let id = GlobalId::from_parts("files", "file", note.id).map_err(|e| Problem::internal(&e))?;
    let blob = ctx
        .blobs()
        .map_err(|e| Problem::internal(&e))?
        .read(scope, &id, &BlobHash::from_bytes(hash), ByteRange::Full)
        .await;
    let Ok(mut blob) = blob else { return Ok(None) };
    // The file's own size is 0 until its upload is settled, so such a note is read later.
    let too_long = || (note.size > 0).then(String::new);
    if long(blob.meta.size) {
        return Ok(too_long());
    }
    let mut bytes = Vec::new();
    while let Some(part) = blob.body.next().await {
        let Ok(part) = part else { return Ok(None) };
        if bytes.len() + part.len() > MAX_BYTES {
            return Ok(too_long());
        }
        bytes.extend_from_slice(&part);
    }
    Ok(Some(String::from_utf8(bytes).unwrap_or_default()))
}

/// The text of an earlier save. `None` when the storage could not give it, or it is too long or no
/// text.
pub(crate) async fn text(
    ctx: &ModuleCtx,
    scope: &TxScope,
    save: &GlobalId,
    hash: &BlobHash,
) -> Result<Option<String>, Problem> {
    let blobs = ctx.blobs().map_err(|e| Problem::internal(&e))?;
    let Ok(mut blob) = blobs.read(scope, save, hash, ByteRange::Full).await else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    while let Some(part) = blob.body.next().await {
        let Ok(part) = part else { return Ok(None) };
        if bytes.len() + part.len() > MAX_BYTES {
            return Ok(None);
        }
        bytes.extend_from_slice(&part);
    }
    Ok(String::from_utf8(bytes).ok())
}

/// Puts the marks of `text` in the place of the note's old ones, unless the note changed since
/// it was looked up, which answers `false`. Without a text the old ones stay. `again` has the
/// note read later.
async fn store(
    ctx: &ModuleCtx,
    scope: &TxScope,
    note: &Stored,
    text: Option<&str>,
    again: bool,
) -> Result<bool, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let same: Option<i64> = sqlx::query_scalar(
        "SELECT content_version FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1 AND content_version = $2 \
         FOR NO KEY UPDATE",
    )
    .bind(note.id)
    .bind(note.content_version)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    if same.is_none() {
        return Ok(false);
    }
    if let Some(text) = text {
        replace(&mut tx, note.id, text).await?;
    }
    sqlx::query(
        "INSERT INTO m_files.note_index \
           (household_id, note_id, content_version, rules, retry_after) \
         VALUES (core.current_household(), $1, $2, $3, \
                 clock_timestamp() + make_interval(secs => $4)) \
         ON CONFLICT (household_id, note_id) DO UPDATE \
         SET content_version = EXCLUDED.content_version, rules = EXCLUDED.rules, \
             retry_after = EXCLUDED.retry_after",
    )
    .bind(note.id)
    .bind(note.content_version)
    .bind(RULES)
    .bind(again.then_some(RETRY_AFTER.as_secs_f64()))
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    tx.commit().await?;
    Ok(true)
}

async fn replace(tx: &mut HouseholdTx, id: Uuid, text: &str) -> Result<(), Problem> {
    let marks = note_marks::read(text);
    let links = marks.links.into_iter().map(|link| {
        let kind = if link.embed { "embed" } else { "link" };
        (kind, note_marks::key(&link.name), link.name)
    });
    let tags = marks
        .tags
        .into_iter()
        .map(|tag| ("tag", name_key(&tag), tag));
    // Only what may lead to a note; other files keep their names.
    let addresses = marks.addresses.into_iter().filter_map(|address| {
        let path = address.path;
        note_marks::is_note(&path).then(|| ("address", note_marks::key(&path), path))
    });
    let rows: BTreeSet<(&str, String, String)> = links
        .chain(tags)
        .chain(addresses)
        .filter(|(_, _, text)| (1..=MAX_TEXT).contains(&text.len()) && !text.contains('\0'))
        .collect();
    let mut columns = (Vec::new(), Vec::new(), Vec::new());
    for (kind, key, text) in rows {
        columns.0.push(kind);
        columns.1.push(key);
        columns.2.push(text);
    }
    sqlx::query(
        "DELETE FROM m_files.note_marks \
         WHERE household_id = core.current_household() AND note_id = $1",
    )
    .bind(id)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    sqlx::query(
        "INSERT INTO m_files.note_marks (household_id, note_id, kind, key, text) \
         SELECT core.current_household(), $1, m.kind, m.key, m.text \
           FROM unnest($2::text[], $3::text[], $4::text[]) AS m(kind, key, text)",
    )
    .bind(id)
    .bind(columns.0)
    .bind(columns.1)
    .bind(columns.2)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(())
}

/// The job takes no parameters: it works on its household's notes.
#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

impl JobPayload for Empty {
    const KIND: &'static str = JOB;
}

/// One waiting run is enough, however many notes changed.
fn request() -> EnqueueRequest {
    EnqueueRequest::new(JOB, "{}").dedup_key(JOB)
}

async fn job_run(slot: Slot, job: JobCtx) -> JobOutcome {
    let Some(ctx) = slot.get() else {
        return JobOutcome::Retry {
            after: Some(Duration::from_millis(500)),
            code: error_code("not-ready"),
        };
    };
    let Some(scope) = job.scope() else {
        return JobOutcome::Permanent {
            code: error_code("wrong-scope"),
        };
    };
    let result = async {
        if run(ctx, &scope, RUN).await? {
            let mut tx = ctx.begin(&scope).await?;
            ctx.jobs()
                .map_err(|e| Problem::internal(&e))?
                .enqueue(&mut tx, request())
                .await
                .map_err(|e| Problem::internal(&e))?;
            tx.commit().await?;
        }
        Ok::<_, Problem>(())
    };
    match result.await {
        Ok(()) => JobOutcome::Done,
        Err(problem) => {
            tracing::warn!(problem = ?problem, "Reading the links of notes failed");
            JobOutcome::Retry {
                after: None,
                code: error_code("note-index-failed"),
            }
        }
    }
}

/// Asks for a run when a note got content the marks are not from.
#[derive(Debug)]
struct Changed(Slot);

impl EventHandler for Changed {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let tx = delivery
                .household_tx()
                .ok_or_else(|| error_code("wrong-scope"))?;
            let ctx = self.0.get().ok_or_else(|| error_code("not-ready"))?;
            let stale: bool = sqlx::query_scalar(concat!(
                "SELECT EXISTS (SELECT 1",
                stale!(),
                "AND n.id = $2)"
            ))
            .bind(RULES)
            .bind(event.subject.uuid())
            .fetch_one(tx.conn())
            .await
            .map_err(|_| error_code("lookup-failed"))?;
            if stale {
                ctx.jobs()
                    .map_err(|_| error_code("jobs-unavailable"))?
                    .enqueue(tx, request())
                    .await
                    .map_err(|_| error_code("enqueue-failed"))?;
            }
            Ok(())
        })
    }
}

/// Adds the job. A saved note is read at once; the schedule covers notes from before the
/// update and files that became notes by a new name.
pub(crate) fn contribute(contributions: &mut Contributions, slot: &Slot) {
    let job = Arc::clone(slot);
    contributions.add(
        JobKind::new(
            JOB,
            typed_handler(move |ctx, _: Empty| job_run(Arc::clone(&job), ctx)),
        )
        .priority(-1)
        .lease(Duration::from_secs(150)),
    );
    contributions.add(RecurringJob::new(JOB, JOB, "*/1 * * * *").per_household());
    contributions.add(EventSubscriber::new(
        JOB,
        [
            "dev.stube.files.file.created",
            "dev.stube.files.file.updated",
            "dev.stube.files.file.restored",
        ],
        Arc::new(Changed(Arc::clone(slot))),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_panic_ends_only_its_note() {
        assert!(ended(async { Ok(()) }).await);
        assert!(!ended(async { Err(Problem::internal(&InvalidHash)) }).await);
        assert!(!ended(async { panic!("a bad note") }).await);
    }
}
