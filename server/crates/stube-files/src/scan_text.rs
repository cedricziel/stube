//! The words recognized on the pages of a scanned PDF, per household and content hash (the
//! table `scan_text`, files-search-scans). The search document of a scan reads it.

use std::collections::HashMap;
use std::time::Duration;

use stube_sdk::db::sqlx;
use stube_sdk::openapi::ToSchema;
use stube_sdk::{HouseholdTx, ModuleCtx, Principal, PrincipalKind, Problem, TxScope};

use crate::content_text::{MAX_PDF_BYTES, Pending, with_gone};
use crate::items::NodeItem;
use crate::search::{LAST_TEXT_STEP, next_step};

/// The version of the reader and of how its output is cleaned. Raise it when the stored
/// text would come out different: every row below it is made again, and keeps its old text
/// until the new arrives.
pub const READER_VERSION: i16 = 2;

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
        "SELECT n.blob_hash, max(n.size) AS size, false AS office FROM m_files.nodes n \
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

/// What a person is told about the reading of a scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, ToSchema)]
#[schema(as = FilesScanReading)]
#[serde(rename_all = "kebab-case")]
pub enum Reading {
    /// Not read yet, or to be read again.
    Waiting,
    /// Search finds its words.
    Read,
    /// Search finds the words of some pages.
    Partial,
    /// No words on any page.
    NoWords,
    /// No page could be read.
    Failed,
    /// The household turned reading off.
    Off,
}

impl Reading {
    /// Every value, as the API writes it.
    pub(crate) const ALL: [&'static str; 6] =
        ["waiting", "read", "partial", "no-words", "failed", "off"];

    /// What the stored row says; `None` for an encrypted file, which nothing reads.
    fn of(status: Option<&str>, version: i16, step: i32) -> Option<Self> {
        // As `pending` selects: these are read again while the file has steps left.
        let again = version < READER_VERSION && i64::from(step) <= LAST_TEXT_STEP;
        match status {
            None => Some(Self::Waiting),
            Some("read") => Some(Self::Read),
            Some("partial") => Some(Self::Partial),
            Some("protected") => None,
            Some("later" | "off") if i64::from(step) <= LAST_TEXT_STEP => Some(Self::Waiting),
            Some(_) if again => Some(Self::Waiting),
            Some("no-words") => Some(Self::NoWords),
            Some(_) => Some(Self::Failed),
        }
    }
}

/// Sets [`NodeItem::scan_text`] on the scans among `items`, in one query. The caller has
/// checked that `principal` may view each and that all are live. A share link's bearer is
/// told nothing: the answer would say how the household has set up its server.
///
/// # Errors
///
/// The database refuses.
pub(crate) async fn describe(
    tx: &mut HouseholdTx,
    principal: &Principal,
    items: &mut [NodeItem],
) -> Result<(), Problem> {
    if principal.kind() == PrincipalKind::Link {
        return Ok(());
    }
    let candidate = |item: &NodeItem| {
        item.origin == "managed" && item.media_type.as_deref() == Some("application/pdf")
    };
    let hashes: Vec<&str> = items
        .iter()
        .filter(|item| candidate(item))
        .filter_map(|item| item.blake3.as_deref())
        .collect();
    if hashes.is_empty() {
        return Ok(());
    }
    let rows: Vec<(String, Option<String>, i16, i32)> = sqlx::query_as(
        "SELECT encode(c.blob_hash, 'hex'), s.status, coalesce(s.reader_version, 0::smallint), \
                coalesce(s.step, 0) \
         FROM m_files.content_text c \
         LEFT JOIN m_files.scan_text s \
           ON s.household_id = c.household_id AND s.blob_hash = c.blob_hash \
         WHERE c.household_id = core.current_household() AND c.status = 'no-text' \
           AND c.blob_hash IN (SELECT decode(hash, 'hex') FROM unnest($1::text[]) AS h(hash))",
    )
    .bind(&hashes)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let readings: HashMap<String, Reading> = rows
        .into_iter()
        .filter_map(|(hash, status, version, step)| {
            Some((hash, Reading::of(status.as_deref(), version, step)?))
        })
        .collect();
    for item in items.iter_mut().filter(|item| candidate(item)) {
        item.scan_text = item
            .blake3
            .as_ref()
            .and_then(|hash| readings.get(hash))
            .copied();
    }
    Ok(())
}

/// Says `off` for every scan [`describe`] found while the household's switch is off, also
/// before the stored words are erased. Call it without an open transaction: the settings are
/// read in their own.
///
/// # Errors
///
/// The settings service's failure.
pub(crate) async fn apply_switch(
    ctx: &ModuleCtx,
    scope: &TxScope,
    items: &mut [NodeItem],
) -> Result<(), Problem> {
    if items.iter().any(|item| item.scan_text.is_some())
        && !crate::settings::read_scans(ctx, scope).await?
    {
        for item in items {
            item.scan_text = item.scan_text.map(|_| Reading::Off);
        }
    }
    Ok(())
}
