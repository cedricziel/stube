//! Postgres tests of the idempotency table's isolation.

use sqlx::PgConnection;
use stube_sdk::HouseholdId;

use stube_db::testing::TestDb;

use crate::testing::{household, household_tx, migrated};

async fn insert(conn: &mut PgConnection, household: HouseholdId) -> Result<(), sqlx::Error> {
    insert_uuid(conn, household.uuid()).await
}

async fn insert_uuid(conn: &mut PgConnection, household: uuid::Uuid) -> Result<(), sqlx::Error> {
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

async fn insert_instance(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO core.instance_idempotency_keys \
         (principal_id, client_id, key_hash, fingerprint, state, lock_token, locked_until) \
         VALUES (gen_random_uuid(), 'app', sha256(gen_random_uuid()::text::bytea), \
                 sha256('f'), 'in_flight', gen_random_uuid(), now() + interval '60 seconds')",
    )
    .execute(conn)
    .await
    .map(drop)
}

async fn instance_count(conn: &mut PgConnection) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM core.instance_idempotency_keys")
        .fetch_one(conn)
        .await
        .unwrap()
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
async fn instance_scope_can_write_only_the_instance_idempotency_keyspace() {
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
    assert!(insert_uuid(tx.conn(), uuid::Uuid::nil()).await.is_err());
    tx.rollback().await.unwrap();

    let mut tx = db.db().instance_tx().await.unwrap();
    insert_instance(tx.conn()).await.unwrap();
    assert_eq!(instance_count(tx.conn()).await, 1);
    let non_nil_instance_record = sqlx::query(
        "INSERT INTO core.instance_idempotency_keys \
         (household_id, principal_id, client_id, key_hash, fingerprint, state, lock_token, locked_until) \
         VALUES ($1, gen_random_uuid(), 'app', sha256(gen_random_uuid()::text::bytea), \
                 sha256('f'), 'in_flight', gen_random_uuid(), now() + interval '60 seconds')",
    )
    .bind(a)
    .execute(tx.conn())
    .await;
    assert!(non_nil_instance_record.is_err());
    tx.rollback().await.unwrap();

    let mut tx = db.db().instance_tx().await.unwrap();
    insert_instance(tx.conn()).await.unwrap();
    let updated = sqlx::query(
        "UPDATE core.instance_idempotency_keys SET state = 'completed', status = 200, headers = '{}'::jsonb",
    )
    .execute(tx.conn())
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(updated, 1);
    let household_update = sqlx::query(
        "UPDATE core.idempotency_keys SET expires_at = now() \
         WHERE household_id = $1",
    )
    .bind(a)
    .execute(tx.conn())
    .await;
    assert_eq!(household_update.unwrap().rows_affected(), 0);
    tx.commit().await.unwrap();

    let mut tx = db.db().instance_tx().await.unwrap();
    let deleted = sqlx::query("DELETE FROM core.instance_idempotency_keys")
        .execute(tx.conn())
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(deleted, 1);
    assert_eq!(count(tx.conn()).await, 2);
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn sweeper_deletes_only_expired_rows() {
    let db = migrated().await;
    let a = household(&db, "A").await;
    let b = household(&db, "B").await;
    for h in [a, b] {
        let mut tx = household_tx(&db, h).await;
        for _ in 0..3 {
            insert(tx.conn(), h).await.unwrap();
        }
        // Two of each household's three records expire; past by a second.
        sqlx::query(
            "UPDATE core.idempotency_keys SET expires_at = now() - interval '1 second' \
             WHERE ctid IN (SELECT ctid FROM core.idempotency_keys LIMIT 2)",
        )
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    let mut tx = db.db().instance_tx().await.unwrap();
    for _ in 0..3 {
        insert_instance(tx.conn()).await.unwrap();
    }
    sqlx::query(
        "UPDATE core.instance_idempotency_keys SET expires_at = now() - interval '1 second' \
         WHERE ctid IN (SELECT ctid FROM core.instance_idempotency_keys LIMIT 2)",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(super::sweep_expired(db.db()).await.unwrap(), 6);

    let mut tx = db.db().instance_tx().await.unwrap();
    let live: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.idempotency_keys WHERE expires_at > now()")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    assert_eq!((count(tx.conn()).await, live), (2, 2));
    assert_eq!(instance_count(tx.conn()).await, 1);
}

#[tokio::test]
async fn rls_startup_check_passes_on_idempotency_table() {
    let db = migrated().await;

    stube_db::invariants::check_schema(db.db()).await.unwrap();
}

mod store {
    use std::sync::Arc;

    use axum::body::Bytes;
    use sha2::Digest;
    use stube_sdk::problem::{CoreProblem, Problem};
    use stube_sdk::scope::{TxScope, TxSource};
    use stube_sdk::{
        ClientId, IdemBegin, IdemKey, IdemTicket, Idempotency, IdempotencyCompletion, Principal,
        StoredResponse,
    };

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
            let store = PgIdempotency::new(db.db().clone(), crate::testing::sealer()).unwrap();
            let alice = crate::testing::user("t", &[])
                .with_household_id(household)
                .with_client_id(ClientId::new("phone"));
            Self {
                db,
                store,
                household,
                alice,
            }
        }

        async fn begin<'a>(&'a self, key: &'a str, fingerprint: u8) -> Result<IdemBegin, Problem> {
            self.begin_sealed(key, fingerprint, false).await
        }

        async fn begin_sealed<'a>(
            &'a self,
            key: &'a str,
            fingerprint: u8,
            sealed: bool,
        ) -> Result<IdemBegin, Problem> {
            self.store
                .begin(IdemKey {
                    principal: &self.alice,
                    key,
                    fingerprint: [fingerprint; 32],
                    sealed,
                })
                .await
        }

        /// Runs a sealed request under `key` that answers with `TOKEN`.
        async fn complete_sealed(&self, key: &str) {
            let IdemBegin::Execute(ticket) = self.begin_sealed(key, 1, true).await.unwrap() else {
                panic!("expected Execute");
            };
            self.store
                .complete(ticket, &token_response())
                .await
                .unwrap();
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

        /// Lets every lock of the household lapse, as if its request died.
        async fn lapse_lock(&self) {
            self.age("UPDATE core.idempotency_keys SET locked_until = now() - interval '1 second'")
                .await;
        }

        /// Makes every record of the household expire.
        async fn expire(&self) {
            self.age("UPDATE core.idempotency_keys SET expires_at = now() - interval '1 second'")
                .await;
        }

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

    const TOKEN: &str = "stube_pat_s3cr3t-token-value";

    fn token_response() -> StoredResponse {
        StoredResponse {
            status: 201,
            headers: vec![("content-type".into(), "application/json".into())],
            body: Bytes::from(format!(r#"{{"token":"{TOKEN}"}}"#)),
        }
    }

    fn assert_problem(result: Result<IdemBegin, Problem>, expected: CoreProblem) {
        assert_eq!(result.unwrap_err().type_uri(), expected.type_uri());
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
    async fn transactional_completion_filters_headers_before_persisting() {
        let fx = Fixture::new().await;
        let ticket = fx.execute("transactional-headers", 1).await;
        let completion = IdempotencyCompletion::new(Arc::new(fx.store.clone()), ticket);
        let response = StoredResponse {
            status: 201,
            headers: vec![
                ("content-type".into(), "application/json".into()),
                ("location".into(), "/tracks/1".into()),
                ("etag".into(), "\"v1\"".into()),
                ("set-cookie".into(), "secret=1".into()),
            ],
            body: Bytes::from_static(b"created"),
        };
        let source = stube_db::ModuleTxSource::core(fx.db.db().clone());
        let mut tx = TxSource::begin(&source, &TxScope::for_job(fx.household, "idempotency.test"))
            .await
            .unwrap();

        completion.complete(tx.conn(), &response).await.unwrap();
        tx.commit().await.unwrap();

        assert_eq!(
            fx.replay("transactional-headers", 1).await.headers,
            [
                ("content-type".into(), "application/json".into()),
                ("location".into(), "/tracks/1".into()),
                ("etag".into(), "\"v1\"".into()),
            ]
        );
    }

    #[tokio::test]
    async fn transactional_completion_rejects_invalid_and_5xx_without_consuming_ticket() {
        let fx = Fixture::new().await;
        let ticket = fx.execute("transactional-5xx", 1).await;
        let completion = IdempotencyCompletion::new(Arc::new(fx.store.clone()), ticket);
        let source = stube_db::ModuleTxSource::core(fx.db.db().clone());
        let mut tx = TxSource::begin(&source, &TxScope::for_job(fx.household, "idempotency.test"))
            .await
            .unwrap();

        let error = completion
            .complete(tx.conn(), &response(0, b"invalid"))
            .await
            .unwrap_err();
        assert_eq!(error.type_uri(), CoreProblem::Internal.type_uri());

        let error = completion
            .complete(tx.conn(), &response(503, b"unavailable"))
            .await
            .unwrap_err();
        assert_eq!(error.type_uri(), CoreProblem::Internal.type_uri());
        tx.commit().await.unwrap();
        assert_problem(
            fx.begin("transactional-5xx", 1).await,
            CoreProblem::Conflict,
        );

        let mut retry_tx =
            TxSource::begin(&source, &TxScope::for_job(fx.household, "idempotency.test"))
                .await
                .unwrap();
        completion
            .complete(retry_tx.conn(), &response(201, b"created"))
            .await
            .unwrap();
        retry_tx.commit().await.unwrap();
        assert_eq!(
            fx.replay("transactional-5xx", 1).await,
            response(201, b"created")
        );
    }

    #[tokio::test]
    async fn different_fingerprint_is_422_before_takeover() {
        let fx = Fixture::new().await;
        let ticket = fx.execute("k1", 1).await;
        fx.store
            .complete(ticket, &response(201, b"{}"))
            .await
            .unwrap();
        assert_problem(fx.begin("k1", 2).await, CoreProblem::IdempotencyKeyReused);

        // In flight with a lapsed lock: still rejected, not taken over.
        fx.execute("k2", 1).await;
        fx.lapse_lock().await;
        assert_problem(fx.begin("k2", 2).await, CoreProblem::IdempotencyKeyReused);
        fx.execute("k2", 1).await;
    }

    #[tokio::test]
    async fn live_lock_is_409_conflict() {
        let fx = Fixture::new().await;
        fx.execute("k1", 1).await;

        assert_problem(fx.begin("k1", 1).await, CoreProblem::Conflict);
    }

    #[tokio::test]
    async fn lapsed_lock_same_fingerprint_is_taken_over() {
        let fx = Fixture::new().await;
        fx.execute("k1", 1).await;
        fx.lapse_lock().await;

        let ticket = fx.execute("k1", 1).await;
        let retried = response(201, b"retry");
        fx.store.complete(ticket, &retried).await.unwrap();
        assert_eq!(fx.replay("k1", 1).await, retried);
    }

    #[tokio::test]
    async fn takeover_keeps_the_record_alive_while_it_holds_the_lock() {
        let fx = Fixture::new().await;
        fx.execute("k1", 1).await;
        fx.age(
            "UPDATE core.idempotency_keys \
             SET locked_until = now() - interval '1 second', expires_at = now() + interval '1 second'",
        )
        .await;
        fx.execute("k1", 1).await;

        let mut tx = household_tx(&fx.db, fx.household).await;
        let outlives_lock: bool =
            sqlx::query_scalar("SELECT expires_at >= locked_until FROM core.idempotency_keys")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert!(outlives_lock);
    }

    #[tokio::test]
    async fn superseded_ticket_complete_is_ignored() {
        let fx = Fixture::new().await;
        let first = fx.execute("k1", 1).await;
        fx.lapse_lock().await;
        let second = fx.execute("k1", 1).await;

        fx.store
            .complete(first, &response(201, b"first"))
            .await
            .unwrap();
        // The record is still the second request's, in flight.
        assert_problem(fx.begin("k1", 1).await, CoreProblem::Conflict);
        let outcome = response(201, b"second");
        fx.store.complete(second, &outcome).await.unwrap();
        assert_eq!(fx.replay("k1", 1).await, outcome);
    }

    #[tokio::test]
    async fn superseded_ticket_abandon_keeps_new_record() {
        let fx = Fixture::new().await;
        let first = fx.execute("k1", 1).await;
        fx.lapse_lock().await;
        let _second = fx.execute("k1", 1).await;

        fx.store.abandon(first).await;
        assert_problem(fx.begin("k1", 1).await, CoreProblem::Conflict);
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
        fx.expire().await;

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
    async fn sealed_body_contains_no_plaintext_token() {
        let fx = Fixture::new().await;
        let key = "client-secret-key-value";
        fx.complete_sealed(key).await;

        let mut tx = household_tx(&fx.db, fx.household).await;
        let (sealed, row): (bool, String) =
            sqlx::query_as("SELECT sealed, k::text FROM core.idempotency_keys k")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert!(sealed);
        // The row as text shows `bytea` columns in hex.
        let hex = |s: &str| {
            s.bytes().fold(String::new(), |mut out, b| {
                let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{b:02x}"));
                out
            })
        };
        for secret in [TOKEN, key] {
            assert!(
                !row.contains(secret) && !row.contains(&hex(secret)),
                "{row}"
            );
        }
    }

    #[tokio::test]
    async fn sealed_replay_returns_original_token() {
        let fx = Fixture::new().await;
        fx.complete_sealed("k1").await;

        let IdemBegin::Replay(replayed) = fx.begin_sealed("k1", 1, true).await.unwrap() else {
            panic!("expected Replay");
        };
        assert_eq!(replayed, token_response());
    }

    #[tokio::test]
    async fn sealed_record_under_other_key_hash_is_not_replayed() {
        let fx = Fixture::new().await;
        fx.complete_sealed("k1").await;
        // Give the record the hash of `k2`, as if `k2` had sealed it.
        fx.age("UPDATE core.idempotency_keys SET key_hash = sha256('k2')")
            .await;

        assert_problem(fx.begin_sealed("k2", 1, true).await, CoreProblem::Internal);
    }
}

mod layer {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use axum::Router;
    use axum::routing::{any, get, patch, post};
    use http::{HeaderMap, Method, StatusCode};
    use stube_sdk::openapi::openapi::path::Operation;
    use stube_sdk::problem::{CoreProblem, Problem};
    use stube_sdk::{ClientId, Idempotency, ProtocolSpec, RouteMeta, RouteSpec};

    use super::*;
    use crate::idempotency::PgIdempotency;
    use crate::testing::{
        FakeAppPasswordVerifier, FakeVerifier, TestModule, contributions, send_body,
    };
    use crate::{RouteTable, Verifiers, with_error_rendering};

    const SCOPES: [&str; 2] = ["files:read", "files:write"];

    struct Fixture {
        db: TestDb,
        calls: Arc<AtomicUsize>,
        app: Router,
    }

    impl Fixture {
        async fn new() -> Self {
            let db = migrated().await;
            let household = household(&db, "A").await;
            let calls = Arc::new(AtomicUsize::new(0));
            let store: Arc<dyn Idempotency> =
                Arc::new(PgIdempotency::new(db.db().clone(), crate::testing::sealer()).unwrap());
            let app = app(household, &calls, &store);
            Self { db, calls, app }
        }

        async fn send(
            &self,
            method: &str,
            path: &str,
            headers: &[(&str, &str)],
            body: &'static str,
        ) -> (StatusCode, HeaderMap, String) {
            send_body(self.app.clone(), method, path, headers, body).await
        }

        /// Sends the request twice and asserts both ran, neither was a replay and no
        /// record was stored.
        async fn assert_runs_unstored(
            &self,
            method: &str,
            path: &str,
            headers: &[(&str, &str)],
            status: StatusCode,
        ) {
            for _ in 0..2 {
                let (got, response_headers, body) = self.send(method, path, headers, "x").await;
                assert_eq!(got, status, "{body}");
                assert!(!response_headers.contains_key("idempotency-replayed"));
            }
            assert_eq!(self.calls(), 2, "the retry runs again");
            assert_eq!(self.records().await, 0);
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }

        async fn records(&self) -> i64 {
            let mut tx = self.db.db().instance_tx().await.unwrap();
            count(tx.conn()).await
        }
    }

    /// The `files` routes: a create answering 201 with a `Location`, an update that
    /// answers 404, a failing and a slow mutation, a read and a protocol route, each
    /// counting its calls. Tokens: `alice` and `bob` (two accounts of one household,
    /// client `phone`), `alice-mcp` (alice from another client) and `admin` (an
    /// instance admin without a household).
    fn app(
        household: HouseholdId,
        calls: &Arc<AtomicUsize>,
        store: &Arc<dyn Idempotency>,
    ) -> Router {
        let module = files(calls);
        let user = |jti: &str, client: &str| {
            crate::testing::user(jti, &SCOPES)
                .with_household_id(household)
                .with_client_id(ClientId::new(client))
        };
        let alice = user("alice", "phone");
        let alice_mcp = alice.clone().with_client_id(ClientId::new("mcp"));
        // An instance admin's token is bound to no household.
        let admin = stube_sdk::Principal::mint(
            stube_sdk::PrincipalKind::User,
            stube_sdk::Jti::new("admin"),
            ["files:read", "files:write", "instance:admin"]
                .into_iter()
                .collect(),
        )
        .with_account_id(stube_sdk::AccountId::new());
        let verifiers = Verifiers::builder()
            .token(Arc::new(
                FakeVerifier::default()
                    .accept("alice", alice)
                    .accept("alice-mcp", alice_mcp)
                    .accept("bob", user("bob", "phone"))
                    .accept("admin", admin),
            ))
            .app_password(Arc::new(FakeAppPasswordVerifier::default()))
            .build()
            .unwrap();
        with_error_rendering(
            RouteTable::build(&contributions(vec![module]).unwrap())
                .unwrap()
                .router(
                    &crate::testing::ctx,
                    &verifiers,
                    &crate::testing::binding(),
                    &crate::testing::rate_limits(),
                    store,
                ),
        )
    }

    /// The `files` module of [`app`].
    #[expect(
        clippy::too_many_lines,
        reason = "one short route per behaviour under test"
    )]
    fn files(calls: &Arc<AtomicUsize>) -> TestModule {
        let calls = Arc::clone(calls);
        TestModule::new("files", move |c| {
            let counted = |calls: &Arc<AtomicUsize>| {
                let calls = Arc::clone(calls);
                move || calls.fetch_add(1, Ordering::SeqCst) + 1
            };
            let create = counted(&calls);
            let update = counted(&calls);
            let fail = counted(&calls);
            let slow = counted(&calls);
            let crash = counted(&calls);
            let secret = counted(&calls);
            let export = counted(&calls);
            let read = counted(&calls);
            let dav = counted(&calls);
            c.add(RouteSpec::new(
                1,
                Method::POST,
                "/folders",
                post(move |body: String| async move {
                    let n = create();
                    (
                        StatusCode::CREATED,
                        [
                            ("location", format!("/api/files/v1/folders/{n}")),
                            ("content-type", "application/json".to_owned()),
                        ],
                        format!(r#"{{"n":{n},"name":{body:?}}}"#),
                    )
                }),
                Operation::new(),
            ))
            .add(RouteSpec::new(
                1,
                Method::PATCH,
                "/hidden",
                patch(move || async move {
                    update();
                    Problem::core(CoreProblem::NotFound)
                }),
                Operation::new(),
            ))
            .add(RouteSpec::new(
                1,
                Method::POST,
                "/fail",
                post(move || async move {
                    fail();
                    Problem::core(CoreProblem::Internal)
                }),
                Operation::new(),
            ))
            .add(
                RouteSpec::new(
                    1,
                    Method::POST,
                    "/slow",
                    post(move || async move {
                        slow();
                        tokio::time::sleep(Duration::from_secs(5)).await;
                        "late"
                    }),
                    Operation::new(),
                )
                .with_meta(RouteMeta::rest(&Method::POST).with_timeout(Duration::from_millis(100))),
            )
            .add(
                RouteSpec::new(
                    1,
                    Method::POST,
                    "/tokens",
                    post(move || async move { format!("token-{}", secret()) }),
                    Operation::new(),
                )
                .with_meta(
                    RouteMeta::rest(&Method::POST)
                        .with_idempotency(stube_sdk::IdempotencyMode::ReplaySealed),
                ),
            )
            .add(RouteSpec::new(
                1,
                Method::POST,
                "/exports",
                post(move || async move {
                    export();
                    "x".repeat(2 * 1024 * 1024)
                }),
                Operation::new(),
            ))
            .add(RouteSpec::new(
                1,
                Method::POST,
                "/crash",
                post(move || async move {
                    crash();
                    panic!("handler panic");
                }),
                Operation::new(),
            ))
            .add(RouteSpec::new(
                1,
                Method::GET,
                "/items",
                get(move || async move { read().to_string() }),
                Operation::new(),
            ))
            .add(ProtocolSpec::new(
                "/dav/files/{*path}",
                any(move || async move { dav().to_string() }),
            ));
        })
    }

    const ALICE: (&str, &str) = ("authorization", "Bearer alice");
    const ALICE_MCP: (&str, &str) = ("authorization", "Bearer alice-mcp");
    const BOB: (&str, &str) = ("authorization", "Bearer bob");
    const ADMIN: (&str, &str) = ("authorization", "Bearer admin");
    const KEY: (&str, &str) = ("idempotency-key", "\"k1\"");

    #[tokio::test]
    async fn identical_retry_replays_201_with_location_and_replayed_header() {
        let fx = Fixture::new().await;
        let (status, headers, body) = fx
            .send("POST", "/api/files/v1/folders", &[ALICE, KEY], "a")
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert!(!headers.contains_key("idempotency-replayed"));

        let (status, replayed, again) = fx
            .send("POST", "/api/files/v1/folders", &[ALICE, KEY], "a")
            .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(again, body);
        assert_eq!(replayed["location"], headers["location"]);
        assert_eq!(replayed["content-type"], "application/json");
        assert_eq!(replayed["idempotency-replayed"], "true");
        assert_eq!(fx.calls(), 1, "no second folder");
    }

    #[tokio::test]
    async fn different_body_with_the_same_key_is_422() {
        let fx = Fixture::new().await;
        fx.send("POST", "/api/files/v1/folders", &[ALICE, KEY], "a")
            .await;

        let (status, _, body) = fx
            .send("POST", "/api/files/v1/folders", &[ALICE, KEY], "b")
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(
            body.contains("urn:stube:problem:idempotency-key-reused"),
            "{body}"
        );
        assert_eq!(fx.calls(), 1);
    }

    #[tokio::test]
    async fn retry_of_denied_404_replays_404() {
        let fx = Fixture::new().await;
        let (status, _, body) = fx
            .send("PATCH", "/api/files/v1/hidden", &[ALICE, KEY], "{}")
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND);

        let (status, headers, again) = fx
            .send("PATCH", "/api/files/v1/hidden", &[ALICE, KEY], "{}")
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(again, body);
        assert!(again.contains("urn:stube:problem:not-found"), "{again}");
        assert_eq!(headers["idempotency-replayed"], "true");
        assert_eq!(fx.calls(), 1);
    }

    #[tokio::test]
    async fn unquoted_key_is_validation_400() {
        let fx = Fixture::new().await;
        let (status, _, body) = fx
            .send(
                "POST",
                "/api/files/v1/folders",
                &[ALICE, ("idempotency-key", "not-quoted")],
                "a",
            )
            .await;

        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("urn:stube:problem:validation"), "{body}");
        assert_eq!(fx.calls(), 0, "handler not invoked");
    }

    #[tokio::test]
    async fn key_on_get_creates_no_record() {
        Fixture::new()
            .await
            .assert_runs_unstored("GET", "/api/files/v1/items", &[ALICE, KEY], StatusCode::OK)
            .await;
    }

    #[tokio::test]
    async fn anonymous_post_with_key_creates_no_record() {
        Fixture::new()
            .await
            .assert_runs_unstored("POST", "/api/files/v1/folders", &[KEY], StatusCode::CREATED)
            .await;
    }

    #[tokio::test]
    async fn instance_admin_without_household_creates_no_record() {
        Fixture::new()
            .await
            .assert_runs_unstored(
                "POST",
                "/api/files/v1/folders",
                &[ADMIN, KEY],
                StatusCode::CREATED,
            )
            .await;
    }

    #[tokio::test]
    async fn response_500_is_not_stored() {
        Fixture::new()
            .await
            .assert_runs_unstored(
                "POST",
                "/api/files/v1/fail",
                &[ALICE, KEY],
                StatusCode::INTERNAL_SERVER_ERROR,
            )
            .await;
    }

    #[tokio::test]
    async fn timed_out_request_is_not_stored() {
        Fixture::new()
            .await
            .assert_runs_unstored(
                "POST",
                "/api/files/v1/slow",
                &[ALICE, KEY],
                StatusCode::INTERNAL_SERVER_ERROR,
            )
            .await;
    }

    #[tokio::test]
    async fn sealed_route_replays_the_original_token() {
        let fx = Fixture::new().await;
        let (_, _, first) = fx
            .send("POST", "/api/files/v1/tokens", &[ALICE, KEY], "")
            .await;
        let (status, headers, second) = fx
            .send("POST", "/api/files/v1/tokens", &[ALICE, KEY], "")
            .await;

        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["idempotency-replayed"], "true");
        assert_eq!(second, first);
        assert_eq!(fx.calls(), 1);
        let mut tx = fx.db.db().instance_tx().await.unwrap();
        let (sealed, body): (bool, Vec<u8>) =
            sqlx::query_as("SELECT sealed, body FROM core.idempotency_keys")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert!(sealed);
        assert_ne!(body, first.as_bytes());
    }

    #[tokio::test]
    async fn response_over_1_mib_is_sent_whole_and_not_stored() {
        let fx = Fixture::new().await;
        for _ in 0..2 {
            let (status, _, body) = fx
                .send("POST", "/api/files/v1/exports", &[ALICE, KEY], "")
                .await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body.len(), 2 * 1024 * 1024);
        }

        assert_eq!(fx.calls(), 2);
        assert_eq!(fx.records().await, 0);
    }

    #[tokio::test]
    async fn panicking_request_is_not_stored() {
        Fixture::new()
            .await
            .assert_runs_unstored(
                "POST",
                "/api/files/v1/crash",
                &[ALICE, KEY],
                StatusCode::INTERNAL_SERVER_ERROR,
            )
            .await;
    }

    #[tokio::test]
    async fn same_key_other_account_executes_independently() {
        let fx = Fixture::new().await;
        let (_, _, first) = fx
            .send("POST", "/api/files/v1/folders", &[ALICE, KEY], "a")
            .await;
        let (status, headers, second) = fx
            .send("POST", "/api/files/v1/folders", &[BOB, KEY], "a")
            .await;
        let (_, _, third) = fx
            .send("POST", "/api/files/v1/folders", &[ALICE_MCP, KEY], "a")
            .await;

        assert_eq!(status, StatusCode::CREATED);
        assert!(!headers.contains_key("idempotency-replayed"));
        assert_ne!(first, second);
        assert_ne!(second, third);
        assert_eq!(fx.calls(), 3);
        assert_eq!(fx.records().await, 3);
    }

    #[tokio::test]
    async fn protocol_route_ignores_key() {
        Fixture::new()
            .await
            .assert_runs_unstored(
                "PUT",
                "/dav/files/a.txt",
                &[ALICE, ("idempotency-key", "not-quoted")],
                StatusCode::OK,
            )
            .await;
    }
}

/// A database that has no room, which PostgreSQL is asked to say (SQLSTATE 53100).
mod full_database {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use axum::routing::{get, post};
    use http::{Method, StatusCode};
    use stube_db::testing::TestDb;
    use stube_sdk::openapi::openapi::path::Operation;
    use stube_sdk::principal::Jti;
    use stube_sdk::problem::{CoreProblem, Problem};
    use stube_sdk::{ClientId, Idempotency, Principal, RouteMeta, RouteSpec, ScopeLevel};

    use crate::idempotency::PgIdempotency;
    use crate::testing::{
        FakeAppPasswordVerifier, FakeVerifier, TestModule, contributions, send_body,
    };
    use crate::{RouteTable, Verifiers, with_error_rendering};

    async fn save(db: stube_db::Db, full: Arc<AtomicBool>) -> Result<StatusCode, Problem> {
        let mut tx = db.instance_tx().await.map_err(|e| Problem::internal(&e))?;
        if full.load(Ordering::SeqCst) {
            sqlx::query("DO $$ BEGIN RAISE SQLSTATE '53100'; END $$")
                .execute(tx.conn())
                .await
                .map_err(|e| Problem::internal(&e))?;
        }
        Ok(StatusCode::CREATED)
    }

    /// A guest reads that there is no room, and not whose storage is full: not on a link's
    /// own routes, and not before there is a link, as when redeeming one.
    #[tokio::test]
    async fn only_a_member_is_told_which_storage_is_full() {
        let test = TestDb::migrated().await.unwrap();
        stube_db::migrate::migrate(test.db(), &[stube_identity::migrations()])
            .await
            .unwrap();
        let household = stube_db::households::Households::new(test.db().clone())
            .create("A")
            .await
            .unwrap()
            .id;
        let full = Arc::new(AtomicBool::new(true));
        let module = TestModule::new("core", {
            let db = test.db().clone();
            move |c| {
                for (path, scope) in [
                    ("/listing", ScopeLevel::Read),
                    ("/open", ScopeLevel::ExtraOnly),
                ] {
                    let (db, full) = (db.clone(), Arc::clone(&full));
                    c.add(
                        RouteSpec::new(
                            1,
                            Method::GET,
                            path,
                            get(move || save(db.clone(), Arc::clone(&full))),
                            Operation::new(),
                        )
                        .with_meta(RouteMeta::rest(&Method::GET).with_scope(scope)),
                    );
                }
            }
        });
        let member = crate::testing::user("alice", &["core:read"]).with_household_id(household);
        let guest = Principal::mint_link(
            "stube:core:link:018f0000-0000-7000-8000-000000000001"
                .parse()
                .unwrap(),
            household,
            Jti::new("link-1"),
            ["core:read"].into_iter().collect(),
        );
        let verifiers = Verifiers::builder()
            .token(Arc::new(
                FakeVerifier::default()
                    .accept("alice", member)
                    .accept("guest", guest),
            ))
            .app_password(Arc::new(FakeAppPasswordVerifier::default()))
            .build()
            .unwrap();
        let store: Arc<dyn Idempotency> =
            Arc::new(PgIdempotency::new(test.db().clone(), crate::testing::sealer()).unwrap());
        let app = with_error_rendering(
            RouteTable::build(&contributions(vec![module]).unwrap())
                .unwrap()
                .router(
                    &crate::testing::ctx,
                    &verifiers,
                    &crate::testing::binding(),
                    &crate::testing::rate_limits(),
                    &store,
                ),
        );

        for (path, token, told) in [
            ("/api/v1/listing", Some("Bearer alice"), true),
            ("/api/v1/listing", Some("Bearer guest"), false),
            ("/api/v1/open", None, false),
        ] {
            let headers: Vec<_> = token.map(|t| ("authorization", t)).into_iter().collect();
            let (status, _, body) = send_body(app.clone(), "GET", path, &headers, "").await;
            assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE, "{path}: {body}");
            assert!(
                body.contains(CoreProblem::InsufficientStorage.type_uri()),
                "{body}"
            );
            assert_eq!(body.contains("scope"), told, "{path} {token:?}: {body}");
        }
    }

    #[tokio::test]
    async fn a_save_says_there_is_no_room_and_runs_again_once_there_is() {
        let test = TestDb::migrated().await.unwrap();
        stube_db::migrate::migrate(
            test.db(),
            &[stube_identity::migrations(), crate::migrations()],
        )
        .await
        .unwrap();
        let household = stube_db::households::Households::new(test.db().clone())
            .create("A")
            .await
            .unwrap()
            .id;
        let full = Arc::new(AtomicBool::new(true));
        let module = TestModule::new("files", {
            let (db, full) = (test.db().clone(), Arc::clone(&full));
            move |c| {
                let (db, full) = (db.clone(), Arc::clone(&full));
                c.add(RouteSpec::new(
                    1,
                    Method::POST,
                    "/notes",
                    post(move || save(db.clone(), Arc::clone(&full))),
                    Operation::new(),
                ));
            }
        });
        let alice = crate::testing::user("alice", &["files:write"])
            .with_household_id(household)
            .with_client_id(ClientId::new("phone"));
        let verifiers = Verifiers::builder()
            .token(Arc::new(FakeVerifier::default().accept("alice", alice)))
            .app_password(Arc::new(FakeAppPasswordVerifier::default()))
            .build()
            .unwrap();
        let store: Arc<dyn Idempotency> =
            Arc::new(PgIdempotency::new(test.db().clone(), crate::testing::sealer()).unwrap());
        let app = with_error_rendering(
            RouteTable::build(&contributions(vec![module]).unwrap())
                .unwrap()
                .router(
                    &crate::testing::ctx,
                    &verifiers,
                    &crate::testing::binding(),
                    &crate::testing::rate_limits(),
                    &store,
                ),
        );
        let send = || {
            send_body(
                app.clone(),
                "POST",
                "/api/files/v1/notes",
                &[
                    ("authorization", "Bearer alice"),
                    ("idempotency-key", "\"one\""),
                ],
                "text",
            )
        };

        let (status, _, body) = send().await;
        assert_eq!(status, StatusCode::INSUFFICIENT_STORAGE, "{body}");
        assert!(
            body.contains(CoreProblem::InsufficientStorage.type_uri()),
            "{body}"
        );
        assert!(body.contains(r#""scope":"instance""#), "{body}");

        full.store(false, Ordering::SeqCst);
        let (status, headers, body) = send().await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        assert!(!headers.contains_key("idempotency-replayed"));
    }
}
