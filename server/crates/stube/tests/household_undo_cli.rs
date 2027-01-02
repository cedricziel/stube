//! `stube admin deleted-households` and `restore-household`: bringing one back.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/admin_cli.rs"]
mod admin_cli;

use admin_cli::admin;
use stube_db::households::Households;
use stube_db::testing::TestDb;
use stube_sdk::HouseholdId;
use stube_sdk::db::sqlx;

async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    let sources = [stube_db::core_migrations(), stube_identity::migrations()];
    stube_db::migrate::migrate(test_db.db(), &sources)
        .await
        .unwrap();
    test_db
}

#[tokio::test]
async fn deleted_households_are_listed_with_their_day() {
    let test_db = migrated().await;
    let empty = admin(test_db.url(), &["deleted-households"]);
    assert_eq!(empty.status.code(), Some(0), "{empty:?}");
    assert!(empty.stdout.is_empty(), "{empty:?}");
    let said = String::from_utf8_lossy(&empty.stderr);
    assert!(said.contains("No deleted households."), "{said}");
    let households = Households::new(test_db.db().clone());
    let home = households.create("Home").await.unwrap();
    let cabin = households.create("Cabin").await.unwrap();
    let mut tx = test_db.db().instance_tx().await.unwrap();
    for sql in [
        "UPDATE core.households SET deleted_at = '2027-01-01 12:00:00+00', \
           tracked_since = '2027-01-01 12:00:00+00' WHERE name = 'Home'",
        "UPDATE core.households SET deleted_at = '2027-01-03 12:00:00+00', \
           tracked_since = '2027-01-03 12:00:00+00' WHERE name = 'Cabin'",
    ] {
        let q = sqlx::query(sql);
        q.execute(tx.conn()).await.unwrap();
    }
    tx.commit().await.unwrap();
    let listed = admin(test_db.url(), &["deleted-households"]);
    assert_eq!(listed.status.code(), Some(0), "{listed:?}");
    let expected = format!(
        "{}  2027-01-03  Cabin  2027-02-01\n{}  2027-01-01  Home  2027-01-30\n",
        cabin.id.uuid(),
        home.id.uuid()
    );
    assert_eq!(String::from_utf8_lossy(&listed.stdout), expected);
}

#[tokio::test]
async fn restore_brings_a_deleted_household_back() {
    let test_db = migrated().await;
    let households = Households::new(test_db.db().clone());
    let home = households.create("Home").await.unwrap();
    households.soft_delete(home.id).await.unwrap();
    let id = home.id.uuid().to_string();
    let early = admin(test_db.url(), &["restore-household", &id]);
    assert_eq!(early.status.code(), Some(1), "{early:?}");
    let said = String::from_utf8_lossy(&early.stderr);
    assert!(said.contains("try again in 5 minutes"), "{said}");
    let mut tx = test_db.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.households SET deleted_at = deleted_at - interval '5 minutes'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let restored = admin(test_db.url(), &["restore-household", &id]);
    assert_eq!(restored.status.code(), Some(0), "{restored:?}");
    assert!(restored.stdout.is_empty(), "{restored:?}");
    let said = String::from_utf8_lossy(&restored.stderr);
    assert!(said.contains(r#""Home""#), "{said}");
    assert!(said.contains("sign in again"), "{said}");
    let row = households.get(home.id).await.unwrap().unwrap();
    assert!(row.deleted_at.is_none());
}

#[tokio::test]
async fn an_unknown_id_exits_one() {
    let test_db = migrated().await;
    let id = HouseholdId::new();
    let id_text = id.uuid().to_string();
    let output = admin(test_db.url(), &["restore-household", &id_text]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let said = String::from_utf8_lossy(&output.stderr);
    let expected = format!("stube: no deleted household has the ID {}", id.uuid());
    assert!(said.contains(&expected), "{said}");
}

#[test]
fn a_missing_or_malformed_id_shows_the_usage() {
    let url = "postgres://stube@127.0.0.1:1/stube";
    for args in [
        &["restore-household"][..],
        &["restore-household", "not-a-uuid"][..],
        &["deleted-households", "extra"][..],
    ] {
        let output = admin(url, args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {output:?}");
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(said.contains("usage: stube admin"), "{args:?}: {said}");
    }
}
