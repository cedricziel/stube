//! Postgres tests of the idempotency table's isolation.

use sqlx::PgConnection;
use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_sdk::HouseholdId;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};

async fn migrated() -> TestDb {
    let db = TestDb::migrated().await.unwrap();
    migrate(db.db(), &[super::migrations()]).await.unwrap();
    db
}

async fn household(db: &TestDb, name: &str) -> HouseholdId {
    Households::new(db.db().clone())
        .create(name)
        .await
        .unwrap()
        .id
}

async fn household_tx(db: &TestDb, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::new(db.db().clone(), "core")
        .unwrap()
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap()
}

async fn insert(conn: &mut PgConnection, household: HouseholdId) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO core.idempotency_keys \
         (household_id, principal_id, client_id, key_hash, fingerprint, state, lock_token, locked_until) \
         VALUES ($1, gen_random_uuid(), 'app', sha256(gen_random_uuid()::text::bytea), \
                 sha256('f'), 'in_flight', gen_random_uuid(), now() + interval '60 seconds')",
    )
    .bind(household)
    .execute(conn)
    .await
    .map(drop)
}

async fn count(conn: &mut PgConnection) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM core.idempotency_keys")
        .fetch_one(conn)
        .await
        .unwrap()
}

#[tokio::test]
async fn idempotency_table_is_household_isolated() {
    let db = migrated().await;
    let a = household(&db, "A").await;
    let b = household(&db, "B").await;
    let mut tx = household_tx(&db, a).await;
    insert(tx.conn(), a).await.unwrap();
    assert_eq!(count(tx.conn()).await, 1);
    tx.commit().await.unwrap();

    let mut tx = household_tx(&db, b).await;
    assert_eq!(count(tx.conn()).await, 0);
    // Writing into another household is refused by the policy's check.
    assert!(insert(tx.conn(), a).await.is_err());
    tx.rollback().await.unwrap();

    // A connection bound to no household and not in instance scope.
    let mut conn = db.db().pool().acquire().await.unwrap();
    assert_eq!(count(&mut conn).await, 0);
    assert!(insert(&mut conn, a).await.is_err());
}

#[tokio::test]
async fn instance_scope_can_select_and_delete_but_not_insert() {
    let db = migrated().await;
    let a = household(&db, "A").await;
    let b = household(&db, "B").await;
    for h in [a, b] {
        let mut tx = household_tx(&db, h).await;
        insert(tx.conn(), h).await.unwrap();
        tx.commit().await.unwrap();
    }

    let mut tx = db.db().instance_tx().await.unwrap();
    assert_eq!(count(tx.conn()).await, 2);
    assert!(insert(tx.conn(), a).await.is_err());
    tx.rollback().await.unwrap();

    let mut tx = db.db().instance_tx().await.unwrap();
    let deleted = sqlx::query("DELETE FROM core.idempotency_keys")
        .execute(tx.conn())
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(deleted, 2);
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn rls_startup_check_passes_on_idempotency_table() {
    let db = migrated().await;

    stube_db::invariants::check_schema(db.db()).await.unwrap();
}

mod store {
    use axum::body::Bytes;
    use stube_sdk::principal::{ClientId, Jti, PrincipalKind, Scopes};
    use stube_sdk::{
        AccountId, IdemBegin, IdemKey, IdemTicket, Idempotency, Principal, StoredResponse,
    };

    use sha2::Digest;

    use super::*;
    use crate::idempotency::PgIdempotency;

    struct Fixture {
        db: TestDb,
        store: PgIdempotency,
        household: HouseholdId,
        alice: Principal,
    }

    impl Fixture {
        async fn new() -> Self {
            let db = migrated().await;
            let household = household(&db, "A").await;
            let store = PgIdempotency::new(db.db().clone()).unwrap();
            let alice = Principal::mint(PrincipalKind::User, Jti::new("t"), Scopes::default())
                .with_account_id(AccountId::new())
                .with_household_id(household)
                .with_client_id(ClientId::new("phone"));
            Self {
                db,
                store,
                household,
                alice,
            }
        }

        async fn begin<'a>(
            &'a self,
            key: &'a str,
            fingerprint: u8,
        ) -> Result<IdemBegin, stube_sdk::Problem> {
            self.store
                .begin(IdemKey {
                    principal: &self.alice,
                    key,
                    fingerprint: [fingerprint; 32],
                    sealed: false,
                })
                .await
        }

        async fn execute(&self, key: &str, fingerprint: u8) -> IdemTicket {
            match self.begin(key, fingerprint).await.unwrap() {
                IdemBegin::Execute(ticket) => ticket,
                other => panic!("expected Execute, got {other:?}"),
            }
        }

        async fn replay(&self, key: &str, fingerprint: u8) -> StoredResponse {
            match self.begin(key, fingerprint).await.unwrap() {
                IdemBegin::Replay(response) => response,
                other => panic!("expected Replay, got {other:?}"),
            }
        }

        /// Runs `sql` on every record of the household.
        async fn age(&self, sql: &'static str) {
            let mut tx = household_tx(&self.db, self.household).await;
            sqlx::query(sql).execute(tx.conn()).await.unwrap();
            tx.commit().await.unwrap();
        }
    }

    fn response(status: u16, body: &'static [u8]) -> StoredResponse {
        StoredResponse {
            status,
            headers: vec![
                ("content-type".into(), "application/json".into()),
                ("location".into(), "/api/files/v1/folders/X".into()),
            ],
            body: Bytes::from_static(body),
        }
    }

    fn assert_problem(result: Result<IdemBegin, stube_sdk::Problem>, type_uri: &str, status: u16) {
        let problem = result.unwrap_err();
        assert_eq!(problem.type_uri(), type_uri);
        assert_eq!(problem.status().as_u16(), status);
    }

    #[tokio::test]
    async fn first_begin_executes() {
        let fx = Fixture::new().await;

        fx.execute("k1", 1).await;
    }

    #[tokio::test]
    async fn completed_same_fingerprint_replays() {
        let fx = Fixture::new().await;
        let ticket = fx.execute("k1", 1).await;
        let original = response(201, br#"{"id":"X"}"#);
        fx.store.complete(ticket, &original).await.unwrap();

        assert_eq!(fx.replay("k1", 1).await, original);
    }

    #[tokio::test]
    async fn different_fingerprint_is_422_before_takeover() {
        let fx = Fixture::new().await;
        let ticket = fx.execute("k1", 1).await;
        fx.store
            .complete(ticket, &response(201, b"{}"))
            .await
            .unwrap();
        assert_problem(
            fx.begin("k1", 2).await,
            "urn:stube:problem:idempotency-key-reused",
            422,
        );

        // In flight with a lapsed lock: still rejected, not taken over.
        fx.execute("k2", 1).await;
        fx.age("UPDATE core.idempotency_keys SET locked_until = now() - interval '1 second'")
            .await;
        assert_problem(
            fx.begin("k2", 2).await,
            "urn:stube:problem:idempotency-key-reused",
            422,
        );
        fx.execute("k2", 1).await;
    }

    #[tokio::test]
    async fn live_lock_is_409_conflict() {
        let fx = Fixture::new().await;
        fx.execute("k1", 1).await;

        assert_problem(fx.begin("k1", 1).await, "urn:stube:problem:conflict", 409);
    }

    #[tokio::test]
    async fn lapsed_lock_same_fingerprint_is_taken_over() {
        let fx = Fixture::new().await;
        fx.execute("k1", 1).await;
        fx.age("UPDATE core.idempotency_keys SET locked_until = now() - interval '1 second'")
            .await;

        let ticket = fx.execute("k1", 1).await;
        let retried = response(201, b"retry");
        fx.store.complete(ticket, &retried).await.unwrap();
        assert_eq!(fx.replay("k1", 1).await, retried);
    }

    #[tokio::test]
    async fn superseded_ticket_complete_is_ignored() {
        let fx = Fixture::new().await;
        let first = fx.execute("k1", 1).await;
        fx.age("UPDATE core.idempotency_keys SET locked_until = now() - interval '1 second'")
            .await;
        let second = fx.execute("k1", 1).await;

        fx.store
            .complete(first, &response(201, b"first"))
            .await
            .unwrap();
        // The record is still the second request's, in flight.
        assert_problem(fx.begin("k1", 1).await, "urn:stube:problem:conflict", 409);
        let outcome = response(201, b"second");
        fx.store.complete(second, &outcome).await.unwrap();
        assert_eq!(fx.replay("k1", 1).await, outcome);
    }

    #[tokio::test]
    async fn superseded_ticket_abandon_keeps_new_record() {
        let fx = Fixture::new().await;
        let first = fx.execute("k1", 1).await;
        fx.age("UPDATE core.idempotency_keys SET locked_until = now() - interval '1 second'")
            .await;
        let _second = fx.execute("k1", 1).await;

        fx.store.abandon(first).await;
        assert_problem(fx.begin("k1", 1).await, "urn:stube:problem:conflict", 409);
    }

    #[tokio::test]
    async fn abandoned_record_executes_again() {
        let fx = Fixture::new().await;
        let ticket = fx.execute("k1", 1).await;
        fx.store.abandon(ticket).await;

        fx.execute("k1", 1).await;
    }

    #[tokio::test]
    async fn expired_record_is_ignored() {
        let fx = Fixture::new().await;
        let ticket = fx.execute("k1", 1).await;
        fx.store
            .complete(ticket, &response(201, b"old"))
            .await
            .unwrap();
        fx.age("UPDATE core.idempotency_keys SET expires_at = now() - interval '1 second'")
            .await;

        // Even another request may use the key now: the old record is gone.
        fx.execute("k1", 2).await;
    }

    #[tokio::test]
    async fn key_value_is_stored_only_as_hash() {
        let fx = Fixture::new().await;
        let key = "client-secret-key-value";
        let ticket = fx.execute(key, 1).await;
        fx.store
            .complete(ticket, &response(201, b"{}"))
            .await
            .unwrap();

        let mut tx = household_tx(&fx.db, fx.household).await;
        let (row, hash): (String, Vec<u8>) = sqlx::query_as(
            "SELECT encode(convert_to(k::text, 'UTF8'), 'escape'), key_hash \
             FROM core.idempotency_keys k",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert!(!row.contains(key), "{row}");
        assert_eq!(hash, sha2::Sha256::digest(key.as_bytes()).to_vec());
    }

    #[tokio::test]
    async fn sealed_key_is_refused_until_the_store_can_seal() {
        let fx = Fixture::new().await;
        let result = fx
            .store
            .begin(IdemKey {
                principal: &fx.alice,
                key: "k1",
                fingerprint: [1; 32],
                sealed: true,
            })
            .await;

        assert_problem(result, "urn:stube:problem:internal", 500);
    }
}
