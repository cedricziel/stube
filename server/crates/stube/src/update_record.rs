//! The server's half of `update.json` (distribution design D6): when migrations reach a database
//! that already held data and `stube upgrade` did not run for this update, the server says so.
//! It reads the ledger before it migrates, needs no backup login, and never stops a start.
//!
//! Migrations commit one by one, so a start can apply some and die. The decision about the update
//! is therefore written **before** migrating, as a mark (`in_progress`) on the record, and cleared
//! once a start has migrated everything. A restart that finds the mark takes the decision of the
//! start before it, however many migrations that start applied; the mark is never returned by the
//! API.

use std::path::Path;

use serde_json::{Value, json};
use stube_db::Db;
use stube_db::migrate::{self, MigrateError, MigrationSource};
use stube_sdk::db::sqlx;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;

use crate::system::{LastUpdate, UpdateOutcome};

/// The member that marks a record as the decision for an update that is not finished.
const MARK: &str = "in_progress";

/// What the database said before this start migrated.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Before {
    /// The newest `applied_at`; `None` for a new database (no ledger yet, or an empty one).
    newest: Option<OffsetDateTime>,
    /// The database's own time, the `at` of a record this start leaves.
    now: OffsetDateTime,
    /// Whether this start has a migration to apply.
    pending: bool,
}

/// Reads the ledger and whether a migration is pending. Call it before the migrations run.
pub(crate) async fn before(db: &Db, sources: &[MigrationSource]) -> Result<Before, sqlx::Error> {
    let present: bool =
        sqlx::query_scalar("SELECT to_regclass('core.schema_migrations') IS NOT NULL")
            .fetch_one(db.pool())
            .await?;
    let sql = if present {
        "SELECT max(applied_at), now() FROM core.schema_migrations"
    } else {
        "SELECT NULL::timestamptz, now()"
    };
    let (newest, now) = sqlx::query_as(sql).fetch_one(db.pool()).await?;
    let pending = matches!(
        migrate::require_current(db, sources).await,
        Err(MigrateError::Pending { .. })
    );
    Ok(Before {
        newest,
        now,
        pending,
    })
}

/// Before the migrations run: decides what became of the copy step for this update and writes the
/// decision with the mark, so that a start that dies half-way cannot lose it. A failure to write is
/// only logged.
pub(crate) fn prepare(file: &Path, before: Before) {
    let Some(newest) = before.newest else { return };
    if !before.pending {
        return;
    }
    let record = read(file);
    if record
        .as_ref()
        .is_some_and(|r| r.get(MARK) == Some(&json!(true)))
    {
        return;
    }
    let fresh = record
        .as_ref()
        .and_then(|r| serde_json::from_value::<LastUpdate>(r.clone()).ok())
        .is_some_and(|r| OffsetDateTime::parse(&r.at, &Rfc3339).is_ok_and(|at| at > newest));
    let result = match record {
        Some(mut record) if fresh => {
            record[MARK] = json!(true);
            write(file, &record)
        }
        _ => {
            tracing::warn!(
                "this update ran without the copy step: no copy of the database was made first"
            );
            no_step(before.now).and_then(|record| write(file, &record))
        }
    };
    if let Err(error) = result {
        tracing::warn!(%error, "could not leave the record of this update's copy step");
    }
}

/// After every migration succeeded: clears the mark, so a later update is judged on its own.
pub(crate) fn finish(file: &Path) {
    let Some(mut record) = read(file) else { return };
    let Some(members) = record.as_object_mut() else {
        return;
    };
    if members.remove(MARK).is_none() {
        return;
    }
    if let Err(error) = write(file, &record) {
        tracing::warn!(%error, "could not clear the mark on the record of this update");
    }
}

fn read(file: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

fn no_step(at: OffsetDateTime) -> std::io::Result<Value> {
    let record = LastUpdate {
        at: at.format(&Rfc3339).map_err(std::io::Error::other)?,
        outcome: UpdateOutcome::NoStep,
        reason: None,
    };
    let mut record = serde_json::to_value(record)?;
    record[MARK] = json!(true);
    Ok(record)
}

fn write(file: &Path, record: &Value) -> std::io::Result<()> {
    let staged = file.with_extension("json.tmp");
    std::fs::write(&staged, serde_json::to_vec(record)?)?;
    std::fs::rename(&staged, file)
}

#[cfg(test)]
mod tests {
    use stube_db::migrate::{self, MigrationSource};
    use stube_db::testing::TestDb;
    use stube_sdk::time::Duration;

    use super::*;

    fn first() -> Vec<MigrationSource> {
        vec![stube_db::core_migrations()]
    }

    fn both() -> Vec<MigrationSource> {
        vec![stube_db::core_migrations(), stube_identity::migrations()]
    }

    fn three() -> Vec<MigrationSource> {
        let mut sources = both();
        sources.push(stube_authz::migrations());
        sources
    }

    fn four() -> Vec<MigrationSource> {
        let mut sources = three();
        sources.push(stube_jobs::migrations());
        sources
    }

    /// One start that succeeds: read the ledger, decide, migrate `sources`, clear the mark.
    async fn start(db: &Db, file: &Path, sources: &[MigrationSource]) {
        let before = before(db, sources).await.unwrap();
        prepare(file, before);
        migrate::migrate(db, sources).await.unwrap();
        finish(file);
    }

    /// A start that wants `wanted`, applies only `applied` of it and dies: the mark stays.
    async fn dies_half_way(
        db: &Db,
        file: &Path,
        applied: &[MigrationSource],
        wanted: &[MigrationSource],
    ) {
        let before = before(db, wanted).await.unwrap();
        prepare(file, before);
        migrate::migrate(db, applied).await.unwrap();
    }

    fn record(file: &Path) -> Value {
        read(file).unwrap()
    }

    fn leave(file: &Path, at: OffsetDateTime, outcome: &str) {
        let at = at.format(&Rfc3339).unwrap();
        std::fs::write(
            file,
            format!(r#"{{"at":"{at}","outcome":"{outcome}","reason":null}}"#),
        )
        .unwrap();
    }

    async fn newest_applied(db: &Db) -> OffsetDateTime {
        sqlx::query_scalar("SELECT max(applied_at) FROM core.schema_migrations")
            .fetch_one(db.pool())
            .await
            .unwrap()
    }

    /// A database that has `first()` applied and a record the step left after that.
    async fn after_a_step() -> (TestDb, tempfile::TempDir, std::path::PathBuf) {
        let test_db = TestDb::new().await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update.json");
        start(test_db.db(), &file, &first()).await;
        let applied = newest_applied(test_db.db()).await;
        // The step runs just before the migrations of its update.
        leave(&file, applied + Duration::milliseconds(1), "copied");
        (test_db, dir, file)
    }

    #[tokio::test]
    async fn a_fresh_database_writes_nothing() {
        let test_db = TestDb::new().await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update.json");
        start(test_db.db(), &file, &both()).await;
        assert!(!file.exists(), "a new install has no update to record");
    }

    #[tokio::test]
    async fn nothing_applied_leaves_the_record() {
        let test_db = TestDb::new().await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update.json");
        start(test_db.db(), &file, &both()).await;
        leave(
            &file,
            OffsetDateTime::now_utc() - Duration::days(30),
            "copied",
        );
        let bytes = std::fs::read(&file).unwrap();
        start(test_db.db(), &file, &both()).await;
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    }

    #[tokio::test]
    async fn an_old_record_is_replaced() {
        let test_db = TestDb::new().await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update.json");
        start(test_db.db(), &file, &first()).await;
        let applied = newest_applied(test_db.db()).await;
        leave(&file, applied - Duration::days(30), "copied");
        start(test_db.db(), &file, &both()).await;
        let record = record(&file);
        assert_eq!(record["outcome"], "no_step");
        assert_eq!(record["reason"], Value::Null);
        assert!(record.get(MARK).is_none(), "the mark is cleared: {record}");
    }

    #[tokio::test]
    async fn a_missing_or_unreadable_record_is_replaced() {
        let test_db = TestDb::new().await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update.json");
        start(test_db.db(), &file, &first()).await;
        std::fs::write(&file, "not json").unwrap();
        start(test_db.db(), &file, &both()).await;
        assert_eq!(record(&file)["outcome"], "no_step");
    }

    #[tokio::test]
    async fn a_fresh_record_is_kept() {
        let (test_db, _dir, file) = after_a_step().await;
        start(test_db.db(), &file, &both()).await;
        let record = record(&file);
        assert_eq!(record["outcome"], "copied");
        assert!(record.get(MARK).is_none(), "the mark is cleared: {record}");
    }

    #[tokio::test]
    async fn a_restart_after_the_update_leaves_the_record() {
        let test_db = TestDb::new().await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update.json");
        start(test_db.db(), &file, &first()).await;
        start(test_db.db(), &file, &both()).await;
        let bytes = std::fs::read(&file).unwrap();
        start(test_db.db(), &file, &both()).await;
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
    }

    #[tokio::test]
    async fn the_next_update_is_noted_again() {
        let test_db = TestDb::new().await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update.json");
        start(test_db.db(), &file, &first()).await;
        start(test_db.db(), &file, &both()).await;
        let first_record = std::fs::read(&file).unwrap();
        start(test_db.db(), &file, &three()).await;
        assert_ne!(
            std::fs::read(&file).unwrap(),
            first_record,
            "the record of the earlier update must not pass for this update's step"
        );
    }

    #[tokio::test]
    async fn a_start_that_dies_half_way_keeps_the_copy_record() {
        let (test_db, _dir, file) = after_a_step().await;
        // The first start applies one migration of the update and dies before the next.
        dies_half_way(test_db.db(), &file, &both(), &three()).await;
        assert_eq!(
            record(&file)[MARK],
            true,
            "the decision is written before migrating"
        );
        // The container restarts by itself; the step does not run again.
        start(test_db.db(), &file, &three()).await;
        let record = record(&file);
        assert_eq!(record["outcome"], "copied", "{record}");
        assert!(record.get(MARK).is_none(), "the mark is cleared: {record}");
    }

    #[tokio::test]
    async fn a_later_update_without_the_step_is_noted_after_a_half_way_start() {
        let (test_db, _dir, file) = after_a_step().await;
        dies_half_way(test_db.db(), &file, &both(), &three()).await;
        start(test_db.db(), &file, &three()).await;
        // Another update, with no step.
        start(test_db.db(), &file, &four()).await;
        assert_eq!(record(&file)["outcome"], "no_step");
    }

    #[tokio::test]
    async fn a_start_without_the_step_that_dies_half_way_stays_no_step() {
        let test_db = TestDb::new().await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update.json");
        start(test_db.db(), &file, &first()).await;
        dies_half_way(test_db.db(), &file, &both(), &three()).await;
        let decided = record(&file);
        assert_eq!(decided["outcome"], "no_step");
        start(test_db.db(), &file, &three()).await;
        let record = record(&file);
        assert_eq!(record["outcome"], "no_step");
        assert_eq!(
            record["at"], decided["at"],
            "the decision is not made twice"
        );
        assert!(record.get(MARK).is_none(), "the mark is cleared: {record}");
        // And the next update without a step is noted on its own.
        start(test_db.db(), &file, &four()).await;
        assert_ne!(self::record(&file)["at"], decided["at"]);
    }

    #[tokio::test]
    async fn a_mark_left_when_nothing_is_pending_is_cleared() {
        let (test_db, _dir, file) = after_a_step().await;
        dies_half_way(test_db.db(), &file, &both(), &both()).await;
        // Every migration was applied; only the clearing was lost.
        assert_eq!(record(&file)[MARK], true);
        start(test_db.db(), &file, &both()).await;
        let record = record(&file);
        assert_eq!(record["outcome"], "copied");
        assert!(record.get(MARK).is_none(), "{record}");
    }

    #[tokio::test]
    async fn a_file_that_cannot_be_written_stops_nothing() {
        let test_db = TestDb::new().await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("missing-folder").join("update.json");
        start(test_db.db(), &file, &first()).await;
        start(test_db.db(), &file, &both()).await;
        assert!(!file.exists());
    }
}
