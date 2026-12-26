//! The server's half of `update.json` (distribution design D6): when migrations reach a database
//! that already held data and `stube upgrade` did not run for this update, the server says so.
//! It reads the ledger before it migrates, needs no backup login, and never stops a start.

use std::path::Path;

use stube_db::Db;
use stube_sdk::db::sqlx;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;

use crate::system::{LastUpdate, UpdateOutcome};

/// What the migration ledger held before this start migrated.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Before {
    /// The newest `applied_at`; `None` for a new database (no ledger yet, or an empty one).
    newest: Option<OffsetDateTime>,
    /// The database's own time, the `at` of a record this start leaves.
    now: OffsetDateTime,
}

/// Reads the ledger. Call it before the migrations run.
pub(crate) async fn before(db: &Db) -> Result<Before, sqlx::Error> {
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
    Ok(Before { newest, now })
}

/// After the migrations ran: leaves `no_step` when this start applied migrations to a database
/// that held data and the record does not come from the step of this update. A failure to write
/// is only logged.
pub(crate) fn settle(file: &Path, before: Before, applied: usize) {
    let Some(newest) = before.newest else { return };
    if applied == 0 || step_ran(file, newest) {
        return;
    }
    tracing::warn!("this update ran without the copy step: no copy of the database was made first");
    if let Err(error) = write(file, before.now) {
        tracing::warn!(%error, "could not leave the record that this update ran without the copy step");
    }
}

/// The step runs before the server migrates, so its record is later than every earlier migration.
fn step_ran(file: &Path, newest_before: OffsetDateTime) -> bool {
    let Ok(bytes) = std::fs::read(file) else {
        return false;
    };
    let Ok(record) = serde_json::from_slice::<LastUpdate>(&bytes) else {
        return false;
    };
    OffsetDateTime::parse(&record.at, &Rfc3339).is_ok_and(|at| at > newest_before)
}

fn write(file: &Path, at: OffsetDateTime) -> std::io::Result<()> {
    let record = LastUpdate {
        at: at.format(&Rfc3339).map_err(std::io::Error::other)?,
        outcome: UpdateOutcome::NoStep,
        reason: None,
    };
    let staged = file.with_extension("json.tmp");
    std::fs::write(&staged, serde_json::to_vec(&record)?)?;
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

    /// One start: read the ledger, migrate `sources`, settle the record.
    async fn start(db: &Db, file: &Path, sources: &[MigrationSource]) {
        let before = before(db).await.unwrap();
        let report = migrate::migrate(db, sources).await.unwrap();
        settle(file, before, report.applied.len());
    }

    fn record(file: &Path) -> Option<serde_json::Value> {
        serde_json::from_slice(&std::fs::read(file).ok()?).ok()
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
        let record = record(&file).unwrap();
        assert_eq!(record["outcome"], "no_step");
        assert_eq!(record["reason"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn a_missing_or_unreadable_record_is_replaced() {
        let test_db = TestDb::new().await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update.json");
        start(test_db.db(), &file, &first()).await;
        std::fs::write(&file, "not json").unwrap();
        start(test_db.db(), &file, &both()).await;
        assert_eq!(record(&file).unwrap()["outcome"], "no_step");
    }

    #[tokio::test]
    async fn a_fresh_record_is_kept() {
        let test_db = TestDb::new().await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("update.json");
        start(test_db.db(), &file, &first()).await;
        let applied = newest_applied(test_db.db()).await;
        leave(&file, applied + Duration::seconds(1), "copied");
        let bytes = std::fs::read(&file).unwrap();
        start(test_db.db(), &file, &both()).await;
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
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
        // A later update brings one more migration and again no step.
        let mut more = both();
        more.push(stube_authz::migrations());
        start(test_db.db(), &file, &more).await;
        assert_ne!(
            std::fs::read(&file).unwrap(),
            first_record,
            "the record of the earlier update must not pass for this update's step"
        );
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
