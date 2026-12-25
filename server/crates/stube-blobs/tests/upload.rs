//! Upload reservations against the staging volume (blob-storage task 10.2): the startup
//! free space bounds every write, not just the declared length.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::Arc;

use object_store::memory::InMemory;
use stube_blobs::backend::Backend;
use stube_blobs::reservation::Reservation;
use stube_blobs::store::{BlobStore, StoreSettings};
use stube_blobs::usage::DefaultQuotas;
use stube_sdk::{AccountId, BlobError, HouseholdId, QuotaScope};

const SETTINGS: StoreSettings = StoreSettings {
    max_size: 1 << 30,
    claim_ttl: std::time::Duration::from_secs(86_400),
    upload_expiry: std::time::Duration::from_secs(86_400),
    gc_grace: std::time::Duration::from_secs(7 * 86_400),
    gc_delete: false,
    staging_available: u64::MAX,
    quotas: DefaultQuotas {
        household: stube_blobs::config::Quota::Unlimited,
        account: stube_blobs::config::Quota::Unlimited,
    },
};

/// A store whose staging volume reports `available` free bytes.
async fn store(
    available: u64,
) -> (
    stube_db::testing::TestDb,
    BlobStore,
    HouseholdId,
    tempfile::TempDir,
) {
    let test_db = common::migrated().await;
    let staging = tempfile::tempdir().unwrap();
    let store = BlobStore::new(
        test_db.db().clone(),
        Backend::from_parts(Arc::new(InMemory::new()), staging.path().to_owned())
            .with_available_space(available),
        SETTINGS,
    );
    let household = common::household(test_db.db(), "H").await;
    (test_db, store, household, staging)
}

#[tokio::test]
async fn a_write_past_the_staging_volume_is_507_scope_instance() {
    let (_db, store, household, staging) = store(4).await;
    let path = staging.path().join("staged");
    let mut reservation = Reservation::new(store, household, Some(AccountId::new()), path);

    let error = reservation.grow_to(10).await.unwrap_err();

    assert_eq!(
        error,
        BlobError::InsufficientStorage {
            scope: QuotaScope::Instance
        }
    );
    reservation.abort().await;
}

#[tokio::test]
async fn a_write_within_the_staging_volume_is_admitted() {
    let (_db, store, household, staging) = store(1 << 20).await;
    let path = staging.path().join("staged");
    let mut reservation = Reservation::new(store, household, Some(AccountId::new()), path);

    reservation.grow_to(10).await.unwrap();

    reservation.abort().await;
}
