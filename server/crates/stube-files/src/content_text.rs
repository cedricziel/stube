//! The words of a PDF or an office document, per household and content hash (the table
//! `content_text`). The recurring job in [`crate::pdf_text`] fills it; the search document of the
//! file reads it.

use stube_sdk::db::sqlx;
use stube_sdk::{HouseholdTx, Problem};
use uuid::Uuid;

/// The version of the extractor and of how its output is cleaned. Raise it when the stored
/// text would come out different: every row below it is made again, and keeps its old text
/// until the new arrives.
pub const EXTRACTOR_VERSION: i16 = 2;

const _: () = assert!(
    EXTRACTOR_VERSION > 0 && EXTRACTOR_VERSION < 16,
    "the search revision of a document holds 16 extractor versions beside its scan steps"
);

/// The version of `stube-document-text` and of how its answer becomes words, counted from
/// 256. It is raised like [`EXTRACTOR_VERSION`], and either leaves the other's rows alone.
pub const OFFICE_VERSION: i16 = OFFICE + 1;

/// Rows from this version on were made by the reader of office documents, the others by the
/// reader of PDFs.
const OFFICE: i16 = 256;

const _: () = assert!(OFFICE_VERSION > OFFICE && OFFICE_VERSION < OFFICE + 16);

/// The largest PDF read, in bytes.
pub const MAX_PDF_BYTES: i64 = 100 * 1024 * 1024;

/// The largest office document read, in bytes.
pub const MAX_OFFICE_BYTES: i64 = 50 * 1024 * 1024;

/// The most bytes of text one row holds.
pub const MAX_TEXT_BYTES: usize = 256 * 1024;

/// How reading one file ended. Every status but `text` leaves the file with its name words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// The text layer, stored.
    Text,
    /// Only whitespace: a scan, an image or an empty page.
    NoText,
    /// The file is encrypted, or forbids reading its text.
    Protected,
    /// The extractor hit its time, memory or output limit.
    TooBig,
    /// The extractor failed on the file.
    Failed,
    /// The content is no PDF and no office document, whatever the name says; it was never given
    /// to a reader.
    NotPdf,
    /// The file could not be read from storage, or the machine kept refusing to run it: it is
    /// tried again later, after files that were never tried.
    Later,
}

impl Status {
    /// The value stored and counted.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::NoText => "no-text",
            Self::Protected => "protected",
            Self::TooBig => "too-big",
            Self::Failed => "failed",
            Self::NotPdf => "not-pdf",
            Self::Later => "later",
        }
    }
}

/// Names `gone`, the nodes in the trash and everything below them, for the query that follows.
/// Only the trashed node itself carries the mark.
macro_rules! with_gone {
    () => {
        "WITH RECURSIVE gone AS ( \
           SELECT id FROM m_files.nodes \
           WHERE household_id = core.current_household() AND trashed_at IS NOT NULL \
           UNION \
           SELECT b.id FROM m_files.nodes b JOIN gone g ON b.parent_id = g.id \
           WHERE b.household_id = core.current_household()) "
    };
}
pub(crate) use with_gone;

/// A file content that has no current row.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Pending {
    /// The content hash.
    pub blob_hash: Vec<u8>,
    /// The size in bytes.
    pub size: i64,
    /// A file that holds it is an office document by its type or name.
    pub office: bool,
}

/// The versions the readers work to; `None` for one that is not installed.
#[derive(Debug, Clone, Copy)]
pub struct Versions {
    /// The reader of PDFs.
    pub pdf: Option<i16>,
    /// The reader of office documents.
    pub office: Option<i16>,
}

impl Versions {
    /// Both readers as this server has them.
    pub const CURRENT: Self = Self {
        pdf: Some(EXTRACTOR_VERSION),
        office: Some(OFFICE_VERSION),
    };
}

/// Stores the outcome for `hash`, replacing an older row at once so that search never loses
/// words while a raised extractor version works through the backlog.
///
/// # Errors
///
/// The database refuses.
pub async fn store(
    tx: &mut HouseholdTx,
    hash: &[u8],
    status: Status,
    text: &str,
) -> Result<(), Problem> {
    store_at(tx, hash, status, text, EXTRACTOR_VERSION).await
}

/// [`store`] for extractor version `version`.
///
/// # Errors
///
/// The database refuses.
pub async fn store_at(
    tx: &mut HouseholdTx,
    hash: &[u8],
    status: Status,
    text: &str,
    version: i16,
) -> Result<(), Problem> {
    sqlx::query(
        "INSERT INTO m_files.content_text (household_id, blob_hash, status, extractor_version, text) \
         VALUES (core.current_household(), $1, $2, $3, $4) \
         ON CONFLICT (household_id, blob_hash) DO UPDATE \
         SET status = EXCLUDED.status, extractor_version = EXCLUDED.extractor_version, \
             text = EXCLUDED.text, extracted_at = clock_timestamp(), retry_after = NULL",
    )
    .bind(hash)
    .bind(status.as_str())
    .bind(version)
    .bind(text)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// Has `hash` read again after `after`, keeping the words an older row holds. Without a row it
/// stores the status `later`, so that nobody reads the file again before then.
///
/// # Errors
///
/// The database refuses.
pub async fn defer(
    tx: &mut HouseholdTx,
    hash: &[u8],
    version: i16,
    after: std::time::Duration,
) -> Result<(), Problem> {
    sqlx::query(
        "INSERT INTO m_files.content_text \
           (household_id, blob_hash, status, extractor_version, text, retry_after) \
         VALUES (core.current_household(), $1, 'later', $2, '', \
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

/// The stored words of one content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    /// The text.
    pub text: String,
    /// The extractor version that made it.
    pub extractor_version: i16,
}

impl Stored {
    /// The reader's own version, for the search revision of the file.
    pub(crate) fn step(&self) -> i64 {
        i64::from(self.extractor_version % OFFICE)
    }
}

/// Whether `hash` has stored words in this household. A row of an older extractor version
/// still counts.
///
/// # Errors
///
/// The database refuses.
pub async fn has_text(tx: &mut HouseholdTx, hash: &[u8]) -> Result<bool, Problem> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM m_files.content_text \
         WHERE household_id = core.current_household() AND blob_hash = $1 AND status = 'text')",
    )
    .bind(hash)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// The words stored for `hash` in this household, with the extractor version that made them.
///
/// # Errors
///
/// The database refuses.
pub async fn text(tx: &mut HouseholdTx, hash: &[u8]) -> Result<Option<Stored>, Problem> {
    let row: Option<(String, i16)> = sqlx::query_as(
        "SELECT text, extractor_version FROM m_files.content_text \
         WHERE household_id = core.current_household() AND blob_hash = $1 AND status = 'text'",
    )
    .bind(hash)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(row.map(|(text, extractor_version)| Stored {
        text,
        extractor_version,
    }))
}

/// Up to `limit` PDFs and office documents to read, one per content: first those never tried, then those with a row
/// of an older version or a `later` row whose time has come, newest first within each.
///
/// # Errors
///
/// The database refuses.
pub async fn pending(tx: &mut HouseholdTx, limit: i64) -> Result<Vec<Pending>, Problem> {
    pending_at(tx, limit, Versions::CURRENT).await
}

/// [`pending`] for the readers in `versions`: rows of an older version of the same reader are
/// pending too, and an office document that was only looked at as a PDF.
///
/// # Errors
///
/// The database refuses.
pub async fn pending_at(
    tx: &mut HouseholdTx,
    limit: i64,
    versions: Versions,
) -> Result<Vec<Pending>, Problem> {
    sqlx::query_as(concat!(
        with_gone!(),
        ", files AS ( \
           SELECT blob_hash, size, modified_at, \
             (lower(right(name, 8)) LIKE ANY($6) \
              OR coalesce(btrim(lower(split_part(media_type, ';', 1))) = ANY($5), false)) AS office, \
             coalesce(media_type = 'application/pdf', false) AS pdf \
           FROM m_files.nodes \
           WHERE household_id = core.current_household() AND kind = 'file' \
             AND origin = 'managed' AND id NOT IN (SELECT id FROM gone) \
             AND blob_hash IS NOT NULL AND size BETWEEN 1 AND $1) \
         SELECT n.blob_hash, max(n.size) AS size, bool_or(n.office) AS office FROM files n \
         LEFT JOIN m_files.content_text c \
           ON c.household_id = core.current_household() AND c.blob_hash = n.blob_hash \
         WHERE ((n.pdf AND $2::smallint IS NOT NULL) \
                OR (n.office AND $3::smallint IS NOT NULL AND n.size <= $4)) \
           AND (c.blob_hash IS NULL \
                OR ((c.status = 'later' \
                     OR c.extractor_version < CASE WHEN c.extractor_version < $7 THEN $2 ELSE $3 END \
                     OR (n.office AND c.status = 'not-pdf' AND c.extractor_version < $7)) \
                    AND (c.retry_after IS NULL OR c.retry_after <= clock_timestamp()))) \
         GROUP BY n.blob_hash, c.blob_hash \
         ORDER BY (c.blob_hash IS NOT NULL), max(n.modified_at) DESC, n.blob_hash LIMIT $8"
    ))
    .bind(MAX_PDF_BYTES)
    .bind(versions.pdf)
    .bind(versions.office)
    .bind(MAX_OFFICE_BYTES)
    .bind(crate::document_text::TYPES)
    .bind(crate::document_text::EXTENSIONS.map(|extension| format!("_%.{extension}")))
    .bind(OFFICE)
    .bind(limit)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// The live managed files that hold `hash`, with their versions, for the index job.
///
/// # Errors
///
/// The database refuses.
pub async fn holders(tx: &mut HouseholdTx, hash: &[u8]) -> Result<Vec<(Uuid, i64)>, Problem> {
    sqlx::query_as(concat!(
        with_gone!(),
        "SELECT id, version FROM m_files.nodes \
         WHERE household_id = core.current_household() AND kind = 'file' \
           AND origin = 'managed' AND id NOT IN (SELECT id FROM gone) AND blob_hash = $1 \
         ORDER BY id"
    ))
    .bind(hash)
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
        "DELETE FROM m_files.content_text c USING ( \
           SELECT t.blob_hash FROM m_files.content_text t \
           WHERE t.household_id = core.current_household() \
             AND NOT EXISTS (SELECT 1 FROM m_files.nodes n \
                             WHERE n.household_id = t.household_id AND n.blob_hash = t.blob_hash \
                               AND n.kind = 'file' AND n.origin = 'managed' \
                               AND n.id NOT IN (SELECT id FROM gone)) \
           LIMIT $1) lost \
         WHERE c.household_id = core.current_household() AND c.blob_hash = lost.blob_hash"
    ))
    .bind(limit)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(result.rows_affected())
}
