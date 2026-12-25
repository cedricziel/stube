//! After a restore every next version number starts above anything given before.

use sqlx::{Connection, PgConnection};
use stube_db::testing::TestDb;
use stube_db::versions;

type Outcome = Result<(), Box<dyn std::error::Error + Send + Sync>>;

async fn next(db: &TestDb, n: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT core.next_version($1)")
        .bind(n)
        .fetch_one(db.db().pool())
        .await
}

#[tokio::test]
async fn the_next_version_is_above_the_floor_the_last_restore_left() -> Outcome {
    let db = TestDb::migrated().await?;
    // Never restored.
    assert_eq!(next(&db, 0).await?, 1);
    assert_eq!(next(&db, 41).await?, 42);
    versions::raise_floor(db.db()).await?;
    assert_eq!(next(&db, 41).await?, 42);

    let mut admin = PgConnection::connect(db.admin_url()).await?;
    versions::record_floor(&mut admin).await?;
    // Only a server start moves the floor.
    assert_eq!(next(&db, 41).await?, 42);
    versions::raise_floor(db.db()).await?;
    let floor = next(&db, 41).await?;
    // The time of the restore in microseconds, exact in a JSON number.
    assert!(floor > 1_700_000_000_000_000 && floor < 1 << 53, "{floor}");
    assert_eq!(next(&db, floor).await?, floor + 1);

    // Never lowered.
    sqlx::query("SELECT setval('core.version_floor', $1)")
        .bind(floor + 1000)
        .execute(db.db().pool())
        .await?;
    versions::raise_floor(db.db()).await?;
    assert_eq!(next(&db, 41).await?, floor + 1000);
    Ok(())
}
