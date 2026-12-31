//! Approval execution dedup and grant expiry after the approval schema exists.

use sqlx::{Connection, PgConnection};
use stube_sdk::HouseholdId;
use uuid::Uuid;

use crate::test_support::Fixture;

async fn approval_count(tx: &mut PgConnection, household: HouseholdId, binding: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM core.record_approvals \
         WHERE household_id = $1 AND binding_id = $2",
    )
    .bind(household.uuid())
    .bind(binding)
    .fetch_one(tx)
    .await
    .unwrap()
}

const LIVE_GRANT_MICROS: f64 = 3_600_000_000.0;

struct ApprovalSeed {
    household: HouseholdId,
    owner: Uuid,
    creator: Uuid,
    collection: Uuid,
    row: Uuid,
    stock: Uuid,
    minimum: Uuid,
    binding: Uuid,
    tuple: Uuid,
}

impl ApprovalSeed {
    fn new(household: HouseholdId, owner: Uuid, creator: Uuid) -> Self {
        Self {
            household,
            owner,
            creator,
            collection: Uuid::now_v7(),
            row: Uuid::now_v7(),
            stock: Uuid::now_v7(),
            minimum: Uuid::now_v7(),
            binding: Uuid::now_v7(),
            tuple: Uuid::now_v7(),
        }
    }
}

async fn seed_comparison_approval(tx: &mut PgConnection, seed: &ApprovalSeed, expiry_micros: f64) {
    sqlx::query(
        "INSERT INTO core.record_collections \
         (household_id, module, id, owner_id, title) \
         VALUES ($1, 'records', $2, $3, 'Stock')",
    )
    .bind(seed.household.uuid())
    .bind(seed.collection)
    .bind(seed.owner)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.record_fields \
         (household_id, module, collection_id, id, name, kind, ordinal) \
         VALUES ($1, 'records', $2, $3, 'Stock', 'decimal', 0), \
                ($1, 'records', $2, $4, 'Minimum', 'decimal', 1)",
    )
    .bind(seed.household.uuid())
    .bind(seed.collection)
    .bind(seed.stock)
    .bind(seed.minimum)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.record_rows (household_id, module, collection_id, id, cells) \
         VALUES ($1, 'records', $2, $3, '{}'::jsonb)",
    )
    .bind(seed.household.uuid())
    .bind(seed.collection)
    .bind(seed.row)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.record_comparisons \
         (household_id, binding_id, generation, module, collection_id, row_id, \
          stock_field_id, minimum_field_id, creator_id, consumer) \
         VALUES ($1, $2, 1, 'records', $3, $4, $5, $6, $7, 'test')",
    )
    .bind(seed.household.uuid())
    .bind(seed.binding)
    .bind(seed.collection)
    .bind(seed.row)
    .bind(seed.stock)
    .bind(seed.minimum)
    .bind(seed.creator)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.authz_tuples \
         (id, household_id, object_type, object_id, relation, subject_type, \
          subject_id, subject_relation, expires_at) \
         VALUES ($1, $2, 'records/collection', $3, 'reader', 'core/account', $4, NULL, \
                 now() + interval '1 microsecond' * $5::double precision)",
    )
    .bind(seed.tuple)
    .bind(seed.household.uuid())
    .bind(seed.collection)
    .bind(seed.creator)
    .bind(expiry_micros)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.record_approvals \
         (household_id, binding_id, approval_id, rule, generation, module, \
          collection_id, row_id, stock_field_id, minimum_field_id, creator_id, \
          consumer, tuple_id, approved_scopes, action, target, input) \
         VALUES ($1, $2, $3, 'stube:workflows:rule:test', 1, 'records', \
                 $4, $5, $6, $7, $8, 'test', $9, ARRAY['tasks:write'], 'add', 'list', '{}')",
    )
    .bind(seed.household.uuid())
    .bind(seed.binding)
    .bind(Uuid::now_v7())
    .bind(seed.collection)
    .bind(seed.row)
    .bind(seed.stock)
    .bind(seed.minimum)
    .bind(seed.creator)
    .bind(seed.tuple)
    .execute(&mut *tx)
    .await
    .unwrap();
}

#[tokio::test]
async fn execution_dedup_uses_rule_identity() {
    let fx = Fixture::new().await;
    let household = fx.household("Home").await;
    let mut tx = fx.tx(household).await;
    let row = Uuid::now_v7();
    let rule = format!("stube:workflows:rule:{}", Uuid::now_v7());
    let other_rule = format!("stube:workflows:rule:{}", Uuid::now_v7());
    let mut inserted: Vec<String> = sqlx::query_scalar(
        "INSERT INTO core.record_executions (household_id, execution_key, binding_id, rule, \
         generation, module, row_id, revision, action, event_id, approval_id, job_id) VALUES \
         ($1, gen_random_uuid(), gen_random_uuid(), $2, 1, 'records', $3, 1, 'add', \
          gen_random_uuid(), gen_random_uuid(), gen_random_uuid()), \
         ($1, gen_random_uuid(), gen_random_uuid(), $2, 1, 'records', $3, 1, 'add', \
          gen_random_uuid(), gen_random_uuid(), gen_random_uuid()), \
         ($1, gen_random_uuid(), gen_random_uuid(), $4, 1, 'records', $3, 1, 'add', \
          gen_random_uuid(), gen_random_uuid(), gen_random_uuid()) \
         ON CONFLICT DO NOTHING RETURNING rule",
    )
    .bind(household.uuid())
    .bind(&rule)
    .bind(row)
    .bind(&other_rule)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    inserted.sort();
    let mut expected = vec![rule, other_rule];
    expected.sort();
    assert_eq!(inserted, expected);
}

async fn approval_test_seed(fx: &Fixture, household: HouseholdId) -> ApprovalSeed {
    let owner = fx.member(household, "member").await;
    let creator = fx.member(household, "member").await;
    ApprovalSeed::new(
        household,
        owner.account_id().unwrap().uuid(),
        creator.account_id().unwrap().uuid(),
    )
}

#[tokio::test]
async fn expired_grant_renewal_never_revives_approval() {
    let fx = Fixture::new().await;
    let household = fx.household("Home").await;
    let seed = approval_test_seed(&fx, household).await;
    let mut tx = fx.tx(household).await;
    seed_comparison_approval(tx.conn(), &seed, LIVE_GRANT_MICROS).await;
    assert_eq!(approval_count(tx.conn(), household, seed.binding).await, 1);

    sqlx::query(
        "UPDATE core.authz_tuples SET expires_at = now() - interval '1 minute' \
         WHERE household_id = $1 AND id = $2",
    )
    .bind(household.uuid())
    .bind(seed.tuple)
    .execute(tx.conn())
    .await
    .unwrap();
    assert_eq!(approval_count(tx.conn(), household, seed.binding).await, 0);

    sqlx::query(
        "UPDATE core.authz_tuples SET expires_at = NULL WHERE household_id = $1 AND id = $2",
    )
    .bind(household.uuid())
    .bind(seed.tuple)
    .execute(tx.conn())
    .await
    .unwrap();
    assert_eq!(approval_count(tx.conn(), household, seed.binding).await, 0);

    tx.commit().await.unwrap();
}

#[tokio::test]
async fn natural_expiry_then_in_place_renewal_denies_old_consent() {
    let fx = Fixture::new().await;
    let household = fx.household("Home").await;
    let seed = approval_test_seed(&fx, household).await;
    let mut tx = fx.tx(household).await;
    seed_comparison_approval(tx.conn(), &seed, LIVE_GRANT_MICROS).await;
    sqlx::query(
        "UPDATE core.authz_tuples \
         SET expires_at = clock_timestamp() + interval '100 milliseconds' \
         WHERE household_id = $1 AND id = $2",
    )
    .bind(household.uuid())
    .bind(seed.tuple)
    .execute(tx.conn())
    .await
    .unwrap();
    assert_eq!(approval_count(tx.conn(), household, seed.binding).await, 1);
    sqlx::query(
        "SELECT pg_sleep(GREATEST( \
             EXTRACT(EPOCH FROM (expires_at - clock_timestamp()))::double precision + 0.05, \
             0)) \
         FROM core.authz_tuples WHERE household_id = $1 AND id = $2",
    )
    .bind(household.uuid())
    .bind(seed.tuple)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("SAVEPOINT expired_approval_update")
        .execute(tx.conn())
        .await
        .unwrap();
    let error = sqlx::query(
        "UPDATE core.record_approvals SET consumer = consumer \
         WHERE household_id = $1 AND binding_id = $2",
    )
    .bind(household.uuid())
    .bind(seed.binding)
    .execute(tx.conn())
    .await
    .expect_err("expired direct grant must reject approval update");
    let db_error = error
        .as_database_error()
        .expect("approval update must fail in PostgreSQL");
    assert_eq!(
        db_error.message(),
        "shared approval requires an exact direct reader or editor grant"
    );
    sqlx::query("ROLLBACK TO SAVEPOINT expired_approval_update")
        .execute(tx.conn())
        .await
        .unwrap();
    assert_eq!(approval_count(tx.conn(), household, seed.binding).await, 1);
    tx.commit().await.unwrap();

    let mut tx = fx.tx(household).await;
    let expired: bool = sqlx::query_scalar(
        "SELECT expires_at IS NOT NULL AND expires_at <= now() \
         FROM core.authz_tuples WHERE household_id = $1 AND id = $2",
    )
    .bind(household.uuid())
    .bind(seed.tuple)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert!(expired, "old grant must expire by the renewal transaction");
    assert_eq!(approval_count(tx.conn(), household, seed.binding).await, 1);

    sqlx::query(
        "UPDATE core.authz_tuples SET expires_at = NULL WHERE household_id = $1 AND id = $2",
    )
    .bind(household.uuid())
    .bind(seed.tuple)
    .execute(tx.conn())
    .await
    .unwrap();
    assert_eq!(approval_count(tx.conn(), household, seed.binding).await, 0);

    tx.commit().await.unwrap();
}

#[tokio::test]
async fn approval_tables_enforce_forced_household_isolation() {
    let fx = Fixture::new().await;
    let home = fx.household("Home").await;
    let other = fx.household("Other").await;
    let seed = approval_test_seed(&fx, home).await;
    let rule = format!("stube:workflows:rule:{}", Uuid::now_v7());

    let mut tx = fx.tx(home).await;
    seed_comparison_approval(tx.conn(), &seed, LIVE_GRANT_MICROS).await;
    sqlx::query(
        "INSERT INTO core.record_executions \
         (household_id, execution_key, binding_id, rule, generation, module, row_id, \
          revision, action, event_id, approval_id, job_id) \
         VALUES ($1, gen_random_uuid(), $2, $3, 1, 'records', $4, 1, 'add', \
                 gen_random_uuid(), gen_random_uuid(), gen_random_uuid())",
    )
    .bind(home.uuid())
    .bind(seed.binding)
    .bind(&rule)
    .bind(seed.row)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let mut admin = PgConnection::connect(fx.test_db.admin_url()).await.unwrap();
    let protected: Vec<(String, bool)> = sqlx::query_as(
        "SELECT relname::text, relrowsecurity AND relforcerowsecurity FROM pg_class \
         WHERE oid IN ('core.record_approvals'::regclass, 'core.record_executions'::regclass) \
         ORDER BY relname",
    )
    .fetch_all(&mut admin)
    .await
    .unwrap();
    assert_eq!(
        protected,
        vec![
            ("record_approvals".to_owned(), true),
            ("record_executions".to_owned(), true),
        ]
    );

    let mut tx = fx.tx(home).await;
    let owned: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM core.record_approvals), \
                (SELECT count(*) FROM core.record_executions)",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(owned, (1, 1));
    tx.rollback().await.unwrap();

    let mut tx = fx.tx(other).await;
    let visible: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM core.record_approvals), \
                (SELECT count(*) FROM core.record_executions)",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(visible, (0, 0));
    assert_eq!(
        sqlx::query("UPDATE core.record_approvals SET consumer = 'forged' WHERE household_id = $1")
            .bind(home.uuid())
            .execute(tx.conn())
            .await
            .unwrap()
            .rows_affected(),
        0
    );
    assert_eq!(
        sqlx::query("UPDATE core.record_executions SET rule = 'forged' WHERE household_id = $1")
            .bind(home.uuid())
            .execute(tx.conn())
            .await
            .unwrap()
            .rows_affected(),
        0
    );
    tx.commit().await.unwrap();

    let mut tx = fx.tx(home).await;
    let original_consumer: String = sqlx::query_scalar(
        "SELECT consumer FROM core.record_approvals \
         WHERE household_id = $1 AND binding_id = $2",
    )
    .bind(home.uuid())
    .bind(seed.binding)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(original_consumer, "test");
    let original_rule: String = sqlx::query_scalar(
        "SELECT rule FROM core.record_executions WHERE household_id = $1 AND binding_id = $2",
    )
    .bind(home.uuid())
    .bind(seed.binding)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(original_rule, rule);
    tx.rollback().await.unwrap();
}
