//! Records uses the host's module binding even for the same principal and UUID.
#![expect(
    clippy::unwrap_used,
    reason = "a fixture setup failure aborts the integration test"
)]
use stube_db::{households::Households, records::RecordStore, testing::TestDb};
use stube_sdk::{
    AccountId, HouseholdId, Principal, PrincipalKind, Role, Scopes, principal::Jti,
    records::Records,
};
use uuid::Uuid;

fn member(household: HouseholdId) -> Principal {
    Principal::mint(PrincipalKind::User, Jti::new("test"), Scopes::default())
        .with_account_id(AccountId::new())
        .with_household_id(household)
        .with_membership_role(Role::Member)
}

async fn inventory() -> (TestDb, RecordStore, Principal, Uuid) {
    let db = TestDb::migrated().await.unwrap();
    let owner = member(
        Households::new(db.db().clone())
            .create("Home")
            .await
            .unwrap()
            .id,
    );
    let records = RecordStore::new(db.db().clone(), "tables").unwrap();
    let created = records.create(&owner, None, "Inventory").await.unwrap();
    assert_eq!(records.open(&owner, created.id).await.unwrap(), created);
    assert_eq!(
        records.list(&owner).await.unwrap(),
        std::slice::from_ref(&created)
    );
    (db, records, owner, created.id)
}

async fn hidden(records: &RecordStore, actor: &Principal, id: Uuid) {
    assert!(records.list(actor).await.unwrap().is_empty());
    for candidate in [id, Uuid::now_v7()] {
        let error = records.open(actor, candidate).await.unwrap_err();
        assert_eq!(error.status(), 404);
        assert_eq!(error.type_uri(), "urn:stube:problem:not-found");
        assert_eq!(error.detail(), None);
    }
}

#[tokio::test]
async fn second_module_cannot_open_inventory() {
    let (db, _, owner, id) = inventory().await;
    let other = RecordStore::new(db.db().clone(), "other").unwrap();
    hidden(&other, &owner, id).await;
}

#[tokio::test]
async fn ungranted_collection_matches_missing_id() {
    let (db, records, owner, id) = inventory().await;
    hidden(&records, &member(owner.household_id().unwrap()), id).await;
    let elsewhere = Households::new(db.db().clone())
        .create("Other")
        .await
        .unwrap()
        .id;
    hidden(&records, &owner.with_household_id(elsewhere), id).await;
}
