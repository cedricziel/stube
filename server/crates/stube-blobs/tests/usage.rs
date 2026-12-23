//! Quota reservation (blob-storage task 4.2): atomic across racing writers, household
//! first and then account, and all or nothing.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::Arc;

use common::{household, migrated, tx};
use stube_blobs::config::Quota;
use stube_blobs::usage::{DefaultQuotas, reserve, unreserve};
use stube_db::Db;
use stube_sdk::{AccountId, BlobError, HouseholdId, QuotaScope};
use tokio::sync::Barrier;

const UNLIMITED: DefaultQuotas = DefaultQuotas {
    household: Quota::Unlimited,
    account: Quota::Unlimited,
};

async fn set_quota(db: &Db, household: HouseholdId, account: Option<AccountId>, limit: i64) {
    let mut tx = tx(db, household).await;
    sqlx::query(
        "INSERT INTO core.storage_quotas (household_id, account_id, limit_bytes, updated_by) \
         VALUES ($1, $2, $3, gen_random_uuid())",
    )
    .bind(household.uuid())
    .bind(account.map(|a| a.uuid()))
    .bind(limit)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// `(used, reserved)` of one level.
async fn usage(db: &Db, household: HouseholdId, account: Option<AccountId>) -> (i64, i64) {
    let mut tx = tx(db, household).await;
    let row = sqlx::query_as(
        "SELECT used_bytes, reserved_bytes FROM core.storage_usage \
         WHERE household_id = $1 AND account_id IS NOT DISTINCT FROM $2",
    )
    .bind(household.uuid())
    .bind(account.map(|a| a.uuid()))
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    row
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn parallel_reservations_at_the_limit_admit_exactly_one() {
    let test_db = migrated().await;
    let db = test_db.db();

    // Once with the household quota as the limit, once with the account quota.
    for (scope, household_limit, account_limit) in [
        (QuotaScope::Household, Some(100), None),
        (QuotaScope::Account, None, Some(100)),
    ] {
        let h = household(db, "H").await;
        let account = AccountId::new();
        if let Some(limit) = household_limit {
            set_quota(db, h, None, limit).await;
        }
        if let Some(limit) = account_limit {
            set_quota(db, h, Some(account), limit).await;
        }
        // Both writers start from existing usage rows, as after a first upload.
        let mut setup = tx(db, h).await;
        reserve(setup.conn(), h, Some(account), 0, UNLIMITED)
            .await
            .unwrap();
        setup.commit().await.unwrap();

        let barrier = Arc::new(Barrier::new(2));
        let writers = (0..2).map(|_| {
            let (db, barrier) = (db.clone(), Arc::clone(&barrier));
            tokio::spawn(async move {
                let mut tx = tx(&db, h).await;
                barrier.wait().await;
                let result = reserve(tx.conn(), h, Some(account), 60, UNLIMITED).await;
                tx.commit().await.unwrap();
                result
            })
        });
        let mut results = Vec::new();
        for writer in writers.collect::<Vec<_>>() {
            results.push(writer.await.unwrap());
        }

        assert_eq!(
            results.iter().filter(|r| r.is_ok()).count(),
            1,
            "{results:?}"
        );
        assert!(results.contains(&Err(BlobError::InsufficientStorage { scope })));
        assert_eq!(usage(db, h, None).await, (0, 60));
        assert_eq!(usage(db, h, Some(account)).await, (0, 60));
    }
}

#[tokio::test]
async fn reservation_failure_rolls_back_household_part() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = household(db, "H").await;
    let account = AccountId::new();
    // No account quota of its own: the default applies.
    let defaults = DefaultQuotas {
        household: Quota::Unlimited,
        account: Quota::Bytes(10),
    };

    let mut tx = tx(db, h).await;
    let error = reserve(tx.conn(), h, Some(account), 20, defaults)
        .await
        .unwrap_err();
    // The caller commits anyway; the household part must not survive.
    tx.commit().await.unwrap();

    assert_eq!(
        error,
        BlobError::InsufficientStorage {
            scope: QuotaScope::Account
        }
    );
    assert_eq!(usage(db, h, None).await, (0, 0));
    assert_eq!(usage(db, h, Some(account)).await, (0, 0));

    // Within the limit it succeeds at both levels, and unreserve gives it back.
    let mut tx = common::tx(db, h).await;
    reserve(tx.conn(), h, Some(account), 10, defaults)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(usage(db, h, None).await, (0, 10));
    assert_eq!(usage(db, h, Some(account)).await, (0, 10));
    let mut tx = common::tx(db, h).await;
    unreserve(tx.conn(), h, Some(account), 10).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(usage(db, h, None).await, (0, 0));
    assert_eq!(usage(db, h, Some(account)).await, (0, 0));
}

/// Many uploads of one account reserve and give back at once: `reserve` and `unreserve`
/// must take the household and account rows in the same order.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_reserve_and_unreserve_of_one_account_do_not_deadlock() {
    let test_db = migrated().await;
    let db = test_db.db();
    let h = household(db, "H").await;
    let account = AccountId::new();
    // The account's row first: a statement over both rows then tends to lock it first,
    // as it can on a table that has seen updates.
    let mut setup = tx(db, h).await;
    sqlx::query(
        "INSERT INTO core.storage_usage (household_id, account_id) VALUES ($1, $2), ($1, NULL)",
    )
    .bind(h.uuid())
    .bind(account.uuid())
    .execute(setup.conn())
    .await
    .unwrap();
    setup.commit().await.unwrap();

    let writers: Vec<_> = (0..16)
        .map(|_| {
            let db = db.clone();
            tokio::spawn(async move {
                for _ in 0..20 {
                    let mut reserving = tx(&db, h).await;
                    reserve(reserving.conn(), h, Some(account), 7, UNLIMITED).await?;
                    reserving.commit().await.unwrap();
                    let mut giving_back = tx(&db, h).await;
                    unreserve(giving_back.conn(), h, Some(account), 7).await?;
                    giving_back.commit().await.unwrap();
                }
                Ok::<_, BlobError>(())
            })
        })
        .collect();
    for writer in writers {
        writer.await.unwrap().unwrap();
    }

    assert_eq!(usage(db, h, None).await, (0, 0));
    assert_eq!(usage(db, h, Some(account)).await, (0, 0));
}
