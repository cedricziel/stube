//! The words recognized on the pages of a scanned PDF, per household and content hash (the
//! table `scan_text`, files-search-scans). The search document of a scan reads it.

use std::time::Duration;

use stube_sdk::db::sqlx;
use stube_sdk::{HouseholdTx, Problem};

use crate::content_text::{MAX_PDF_BYTES, Pending, with_gone};
use crate::search::{LAST_TEXT_STEP, next_step};

/// The version of the reader and of how its output is cleaned. Raise it when the stored
/// text would come out different: every row below it is made again, and keeps its old text
/// until the new arrives.
pub const READER_VERSION: i16 = 1;

/// How reading one scan ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Every page was read and words were found.
    Read,
    /// Words of some pages: a page was skipped, or a page or time limit was reached.
    Partial,
    /// No words on any page read.
    NoWords,
    /// The file is encrypted; it is never rendered or read.
    Protected,
    /// No page could be read.
    Failed,
    /// The storage could not give the file, or the machine kept refusing to run it: it is
    /// tried again later.
    Later,
    /// The household turned reading off and the text was erased.
    Off,
}

impl Status {
    /// The value stored and counted.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Partial => "partial",
            Self::NoWords => "no-words",
            Self::Protected => "protected",
            Self::Failed => "failed",
            Self::Later => "later",
            Self::Off => "off",
        }
    }
}

/// Stores the outcome for `hash` made by reader version `version`; true when the stored text
/// changed, so that the documents of the files that hold it must be built again. Once a
/// file's steps are used up it takes no new text.
///
/// # Errors
///
/// The database refuses.
pub async fn store(
    tx: &mut HouseholdTx,
    hash: &[u8],
    status: Status,
    text: &str,
    version: i16,
) -> Result<bool, Problem> {
    let old: Option<(String, i32)> = sqlx::query_as(
        "SELECT text, step FROM m_files.scan_text \
         WHERE household_id = core.current_household() AND blob_hash = $1 FOR UPDATE",
    )
    .bind(hash)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let (old_text, old_step) = old.unwrap_or_default();
    let changed = old_text != text;
    let step = if changed {
        let Some(step) = next_step(i64::from(old_step), text.is_empty()) else {
            return Ok(false);
        };
        step
    } else {
        i64::from(old_step)
    };
    sqlx::query(
        "INSERT INTO m_files.scan_text \
           (household_id, blob_hash, status, reader_version, step, text) \
         VALUES (core.current_household(), $1, $2, $3, $4, $5) \
         ON CONFLICT (household_id, blob_hash) DO UPDATE \
         SET status = EXCLUDED.status, reader_version = EXCLUDED.reader_version, \
             step = EXCLUDED.step, text = EXCLUDED.text, read_at = clock_timestamp(), \
             retry_after = NULL",
    )
    .bind(hash)
    .bind(status.as_str())
    .bind(version)
    .bind(i32::try_from(step).map_err(|error| Problem::internal(&error))?)
    .bind(text)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(changed)
}

/// Has `hash` read again after `after`, keeping the words an older row holds. Without a row it
/// stores the status `later`.
///
/// # Errors
///
/// The database refuses.
pub async fn defer(
    tx: &mut HouseholdTx,
    hash: &[u8],
    version: i16,
    after: Duration,
) -> Result<(), Problem> {
    sqlx::query(
        "INSERT INTO m_files.scan_text \
           (household_id, blob_hash, status, reader_version, retry_after) \
         VALUES (core.current_household(), $1, 'later', $2, \
                 clock_timestamp() + make_interval(secs => $3)) \
         ON CONFLICT (household_id, blob_hash) DO UPDATE SET retry_after = EXCLUDED.retry_after",
    )
    .bind(hash)
    .bind(version)
    .bind(after.as_secs_f64())
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// What the search document of a scan needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scanned {
    /// The recognized text; empty for a status without words.
    pub text: String,
    /// How often the text changed, for the document's revision.
    pub step: i64,
}

/// The row of `hash` in this household, whatever its status.
///
/// # Errors
///
/// The database refuses.
pub async fn scanned(tx: &mut HouseholdTx, hash: &[u8]) -> Result<Option<Scanned>, Problem> {
    let row: Option<(String, i32)> = sqlx::query_as(
        "SELECT text, step FROM m_files.scan_text \
         WHERE household_id = core.current_household() AND blob_hash = $1",
    )
    .bind(hash)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(row.map(|(text, step)| Scanned {
        text,
        step: i64::from(step),
    }))
}

/// Up to `limit` scans to read, one per content: PDFs without a text layer that have no row,
/// then those to be tried again, newest first within each. A content whose text was erased
/// counts as never read.
///
/// # Errors
///
/// The database refuses.
pub async fn pending(
    tx: &mut HouseholdTx,
    limit: i64,
    version: i16,
) -> Result<Vec<Pending>, Problem> {
    sqlx::query_as(concat!(
        with_gone!(),
        "SELECT n.blob_hash, max(n.size) AS size FROM m_files.nodes n \
         JOIN m_files.content_text c \
           ON c.household_id = n.household_id AND c.blob_hash = n.blob_hash \
              AND c.status = 'no-text' \
         LEFT JOIN m_files.scan_text s \
           ON s.household_id = n.household_id AND s.blob_hash = n.blob_hash \
         WHERE n.household_id = core.current_household() AND n.kind = 'file' \
           AND n.origin = 'managed' AND n.id NOT IN (SELECT id FROM gone) \
           AND n.media_type = 'application/pdf' AND n.size BETWEEN 1 AND $1 \
           AND (s.blob_hash IS NULL \
                OR ((s.status IN ('later', 'off') OR s.reader_version < $2) \
                    AND s.step <= $3 \
                    AND (s.retry_after IS NULL OR s.retry_after <= clock_timestamp()))) \
         GROUP BY n.blob_hash, s.blob_hash, s.status \
         ORDER BY (s.blob_hash IS NOT NULL AND s.status <> 'off'), max(n.modified_at) DESC, \
                  n.blob_hash \
         LIMIT $4"
    ))
    .bind(MAX_PDF_BYTES)
    .bind(version)
    .bind(i32::try_from(LAST_TEXT_STEP).map_err(|error| Problem::internal(&error))?)
    .bind(limit)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// Takes the words of up to `limit` rows that are not `off` yet, for a household that turned
/// reading off. Returns each content hash with whether it held words; only then its step rises.
///
/// # Errors
///
/// The database refuses.
pub async fn erase(tx: &mut HouseholdTx, limit: i64) -> Result<Vec<(Vec<u8>, bool)>, Problem> {
    sqlx::query_as(
        "UPDATE m_files.scan_text s \
         SET status = 'off', text = '', step = s.step + old.held::int, retry_after = NULL, \
             read_at = clock_timestamp() \
         FROM (SELECT blob_hash, text <> '' AS held FROM m_files.scan_text \
               WHERE household_id = core.current_household() AND status <> 'off' \
               LIMIT $1 FOR UPDATE) old \
         WHERE s.household_id = core.current_household() AND s.blob_hash = old.blob_hash \
         RETURNING s.blob_hash, old.held",
    )
    .bind(limit)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// Deletes up to `limit` rows no live managed file holds the hash of; returns how many.
///
/// # Errors
///
/// The database refuses.
pub async fn sweep(tx: &mut HouseholdTx, limit: i64) -> Result<u64, Problem> {
    let result = sqlx::query(concat!(
        with_gone!(),
        "DELETE FROM m_files.scan_text s USING ( \
           SELECT t.blob_hash FROM m_files.scan_text t \
           WHERE t.household_id = core.current_household() \
             AND NOT EXISTS (SELECT 1 FROM m_files.nodes n \
                             WHERE n.household_id = t.household_id AND n.blob_hash = t.blob_hash \
                               AND n.kind = 'file' AND n.origin = 'managed' \
                               AND n.id NOT IN (SELECT id FROM gone)) \
           LIMIT $1) lost \
         WHERE s.household_id = core.current_household() AND s.blob_hash = lost.blob_hash"
    ))
    .bind(limit)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(result.rows_affected())
}
