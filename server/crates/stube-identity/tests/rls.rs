//! Row-level security of the identity tables: instance scope sees every row,
//! a household transaction only its own household's memberships and
//! invitations, and no account rows at all.

pub mod common;

use stube_sdk::scope::{TxScope, TxSource};

use common::Fixture;

#[tokio::test]
async fn household_tx_sees_only_own_memberships() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    let alice = fx.account("alice").await;
    let bob = fx.account("bob").await;
    fx.member(a, alice, "owner").await;
    fx.member(b, bob, "owner").await;
    fx.invitation(a).await;
    fx.invitation(b).await;

    let mut tx = fx
        .tx_source()
        .begin(&TxScope::for_job(a, "test"))
        .await
        .unwrap();
    let members: Vec<(uuid::Uuid,)> = sqlx::query_as("SELECT account_id FROM core.memberships")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    assert_eq!(members, [(alice.uuid(),)]);
    let invitations: i64 = sqlx::query_scalar("SELECT count(*) FROM core.invitations")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    assert_eq!(invitations, 1);

    // Writing into another household is refused by the policy's check.
    let foreign = sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, 'member', now())",
    )
    .bind(b)
    .bind(alice)
    .execute(tx.conn())
    .await;
    assert!(
        foreign.is_err(),
        "inserted a membership into another household"
    );
}

#[tokio::test]
async fn household_tx_cannot_read_accounts() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let alice = fx.account("alice").await;
    fx.member(a, alice, "owner").await;

    let mut tx = fx
        .tx_source()
        .begin(&TxScope::for_job(a, "test"))
        .await
        .unwrap();
    for table in [
        "accounts",
        "household_settings",
        "join_blocks",
        "recovery_audit",
    ] {
        let rows: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM core.{table}"
        )))
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(rows, 0, "household transaction reads core.{table}");
    }
    let insert = sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES (gen_random_uuid(), 'person', 'mallory', 'Mallory', now())",
    )
    .execute(tx.conn())
    .await;
    assert!(insert.is_err(), "household transaction created an account");
}
