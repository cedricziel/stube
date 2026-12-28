//! The record of restores sits beside the instance settings and nothing that
//! manages settings or households reaches it.

use sqlx::{Connection, PgConnection};
use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::instance_settings::InstanceSettingsStore;
use stube_db::restores;
use stube_db::testing::TestDb;
use stube_sdk::scope::{TxScope, TxSource};

#[tokio::test]
async fn the_record_is_no_setting_and_out_of_a_households_reach()
-> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let db = TestDb::migrated().await?;
    let mut admin = PgConnection::connect(db.admin_url()).await?;
    let mut tx = db.db().instance_tx().await?;
    assert_eq!(restores::list(tx.conn()).await?, None);
    tx.commit().await?;
    restores::record(&mut admin, "2026-01-02T03:04:05Z").await?;

    let settings = InstanceSettingsStore::new([]);
    let read = settings.effective(db.db(), restores::DOCUMENT).await;
    assert!(read.is_err(), "{read:?}");

    let household = Households::new(db.db().clone()).create("A").await?.id;
    let files = ModuleTxSource::new(db.db().clone(), "files")?;
    let mut tx = files
        .begin(&TxScope::for_job(household, "test"))
        .await
        .map_err(|p| p.type_uri().to_owned())?;
    let reached = sqlx::query("UPDATE core.module_instance_settings SET value = '[]'")
        .execute(tx.conn())
        .await;
    assert!(
        reached.map_or(true, |result| result.rows_affected() == 0),
        "a household reached the record"
    );
    drop(tx);

    let mut tx = db.db().instance_tx().await?;
    let listed = restores::list(tx.conn()).await?;
    tx.commit().await?;
    assert_eq!(
        listed
            .as_ref()
            .and_then(|l| l[0]["backup_taken_at"].as_str()),
        Some("2026-01-02T03:04:05Z")
    );
    Ok(())
}
