//! Households in `core.households`, managed in instance scope.

use stube_db::households::{HouseholdError, Households};
use stube_db::testing::TestDb;
use stube_sdk::HouseholdId;

#[tokio::test]
async fn creates_household_with_v7_id() {
    let test_db = TestDb::migrated().await.unwrap();
    let households = Households::new(test_db.db().clone());

    let created = households.create("  The Smiths ").await.unwrap();

    assert_eq!(created.id.uuid().get_version_num(), 7);
    assert_eq!(created.name, "The Smiths");
    assert_eq!(created.deleted_at, None);
    assert_eq!(households.get(created.id).await.unwrap(), Some(created));
}

#[tokio::test]
async fn rejects_blank_name() {
    let test_db = TestDb::migrated().await.unwrap();
    let households = Households::new(test_db.db().clone());

    for name in ["", "   ", &"x".repeat(201), "a\0b", "tab\there"] {
        let err = households.create(name).await.unwrap_err();
        assert!(
            matches!(err, HouseholdError::InvalidName),
            "{name:?}: {err}"
        );
    }
    assert_eq!(households.list_active().await.unwrap(), []);
}

#[tokio::test]
async fn soft_delete_keeps_record_and_hides_from_active() {
    let test_db = TestDb::migrated().await.unwrap();
    let households = Households::new(test_db.db().clone());
    let kept = households.create("Kept").await.unwrap();
    let gone = households.create("Gone").await.unwrap();

    households.soft_delete(gone.id).await.unwrap();

    assert_eq!(households.list_active().await.unwrap(), [kept]);
    let record = households.get(gone.id).await.unwrap().unwrap();
    assert!(record.deleted_at.is_some());
}

#[tokio::test]
async fn soft_delete_twice_keeps_first_time() {
    let test_db = TestDb::migrated().await.unwrap();
    let households = Households::new(test_db.db().clone());
    let household = households.create("Twice").await.unwrap();

    households.soft_delete(household.id).await.unwrap();
    let first = households
        .get(household.id)
        .await
        .unwrap()
        .unwrap()
        .deleted_at;
    households.soft_delete(household.id).await.unwrap();
    let second = households
        .get(household.id)
        .await
        .unwrap()
        .unwrap()
        .deleted_at;

    assert!(first.is_some());
    assert_eq!(first, second);
}

#[tokio::test]
async fn soft_delete_of_unknown_household_is_not_found() {
    let test_db = TestDb::migrated().await.unwrap();
    let households = Households::new(test_db.db().clone());

    let err = households
        .soft_delete(HouseholdId::new())
        .await
        .unwrap_err();

    assert!(matches!(err, HouseholdError::NotFound), "{err}");
}
