//! Fixtures shared by the Photos tests: a migrated database, households, their
//! transactions and the authorization engine over the core built-ins, `files/file` and
//! Photos' own types.

use std::sync::{Arc, Mutex};

use stube_authz::engine::Engine;
use stube_db::households::Households;
use stube_db::migrate::{MigrateError, MigrationSource};
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::blobs::{
    BlobError, BlobHash, BlobMeta, BlobRead, Blobs, ByteRange, ByteStream, Grant, PutReceipt,
};
use stube_sdk::contributions::{AllContributions, ContributionError, ContributionValidator};
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::{
    AccountId, BoxFuture, CORE_ID, Content, ContentRead, GlobalId, HouseholdId, Principal, Problem,
    RouteSpec, Validators,
};

/// Accepts every contribution of a kind a test does not exercise.
pub(crate) struct Unchecked;

impl ContributionValidator for Unchecked {
    fn validate(&self, _: &AllContributions) -> Result<(), Vec<ContributionError>> {
        Ok(())
    }
}

/// `view` on `asset` without `library`, as an album's viewer has it: the asset sits in an
/// album that `to`, a household member, may view. A person cannot be given one photo.
pub(crate) fn through_album(asset: uuid::Uuid, to: &Principal) -> [TupleWrite; 2] {
    let album = uuid::Uuid::now_v7();
    let account = to.account_id().unwrap().uuid();
    [
        TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("photos/asset", asset),
            "in_album",
            SubjectRef::new("photos/album", album),
        )),
        TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("photos/album", album),
            "viewer",
            SubjectRef::new("core/account", account),
        )),
    ]
}

/// Validators that accept every kind Photos contributes, for tests that only need the
/// module's contributions collected.
pub(crate) fn unchecked_validators() -> Validators {
    let mut validators = Validators::new();
    validators
        .register::<stube_sdk::authz::AuthzTypeDef>(Box::new(Unchecked))
        .unwrap();
    validators
        .register::<RouteSpec>(Box::new(Unchecked))
        .unwrap();
    validators
        .register::<stube_sdk::web::WebBundle>(Box::new(Unchecked))
        .unwrap();
    validators
        .register::<stube_sdk::mcp::ToolSpec>(Box::new(Unchecked))
        .unwrap();
    validators
}

/// A database with the core's, the identity's, the authorization's and Photos'
/// migrations applied.
pub(crate) async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    migrate(test_db.db()).await.unwrap();
    test_db
}

/// Applies what Photos needs and its own migrations.
pub(crate) async fn migrate(db: &Db) -> Result<(), MigrateError> {
    migrate_to(db, crate::migrations::MIGRATIONS.len()).await
}

/// Like [`migrate`], with only the first `count` migrations of Photos.
pub(crate) async fn migrate_to(db: &Db, count: usize) -> Result<(), MigrateError> {
    let sources = [
        stube_db::core_migrations(),
        stube_identity::migrations(),
        stube_authz::migrations(),
        MigrationSource::module(crate::MODULE_ID, &crate::migrations::MIGRATIONS[..count]),
    ];
    stube_db::migrate::migrate(db, &sources).await?;
    Ok(())
}

/// A new household.
pub(crate) async fn household(db: &Db, name: &str) -> HouseholdId {
    Households::new(db.clone()).create(name).await.unwrap().id
}

/// A job transaction of `household`.
pub(crate) async fn begin(db: &Db, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::new(db.clone(), crate::MODULE_ID)
        .unwrap()
        .begin(&TxScope::for_job(household, "photos.test"))
        .await
        .unwrap()
}

/// An event delivery transaction for `event` in `household`.
pub(crate) async fn begin_event(
    db: &Db,
    household: HouseholdId,
    event: &str,
) -> (HouseholdTx, TxScope) {
    let scope = TxScope::for_event(household, event);
    let tx = ModuleTxSource::new(db.clone(), crate::MODULE_ID)
        .unwrap()
        .begin(&scope)
        .await
        .unwrap();
    (tx, scope)
}

/// The authorization engine over the core built-ins, the fake `files/file` type and
/// Photos' types.
pub(crate) fn engine() -> Engine {
    let core = stube_authz::builtins::builtins();
    let files = stube_testkit::fake_files::authz_type();
    let mut photos = crate::authz::types().to_vec();
    photos.push(crate::authz::person());
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|def| (CORE_ID, def))
            .chain(std::iter::once(("files", &files)))
            .chain(photos.iter().map(|def| ("photos", def))),
    )
    .unwrap();
    Engine::new(Arc::new(schema))
}

/// A user principal with a fresh account and a membership with `role` in `household`.
pub(crate) async fn member(db: &Db, household: HouseholdId, role: &str) -> Principal {
    let account = AccountId::new();
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', $2, 'Test', now())",
    )
    .bind(account.uuid())
    .bind(format!("u{}", account.uuid().simple()))
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, $3, now())",
    )
    .bind(household)
    .bind(account.uuid())
    .bind(role)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let scopes: Scopes = ["core:read", "core:write", "photos:read", "photos:write"]
        .into_iter()
        .collect();
    Principal::mint(PrincipalKind::User, Jti::new("test"), scopes)
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(match role {
            "owner" => Role::Owner,
            "admin" => Role::Admin,
            "guest" => Role::Guest,
            _ => Role::Member,
        })
}

#[derive(Debug, Default)]
pub(crate) struct ReferenceSet(pub(crate) Mutex<Vec<GlobalId>>);

impl ReferenceSet {
    pub(crate) fn contains(&self, owner: &GlobalId) -> bool {
        self.0.lock().unwrap().contains(owner)
    }
}

impl Blobs for ReferenceSet {
    fn put<'a>(
        &'a self,
        _: &'a TxScope,
        _: ByteStream,
        _: Option<BlobHash>,
        _: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(BlobMeta, PutReceipt), BlobError>> {
        Box::pin(async { Err(BlobError::NotFound) })
    }

    fn read<'a>(
        &'a self,
        _: &'a TxScope,
        _: &'a GlobalId,
        _: &'a BlobHash,
        _: ByteRange,
    ) -> BoxFuture<'a, Result<BlobRead, BlobError>> {
        Box::pin(async { Err(BlobError::NotFound) })
    }

    fn reference<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a BlobHash,
        _: &'a GlobalId,
        _: Grant<'a>,
        _: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        Box::pin(async { Err(BlobError::NotFound) })
    }

    fn release<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        owner: &'a GlobalId,
        _: Option<&'a BlobHash>,
    ) -> BoxFuture<'a, Result<u64, BlobError>> {
        Box::pin(async move {
            let mut refs = self.0.lock().unwrap();
            let before = refs.len();
            refs.retain(|referenced| referenced != owner);
            Ok(u64::try_from(before - refs.len()).unwrap_or_default())
        })
    }
}

pub(crate) struct NoContent;

impl Content for NoContent {
    fn read<'a>(
        &'a self,
        _: &'a TxScope,
        _: &'a GlobalId,
        _: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        Box::pin(async { Err(Problem::core(stube_sdk::CoreProblem::NotFound)) })
    }

    fn read_for<'a>(
        &'a self,
        _: &'a TxScope,
        _: &'a GlobalId,
        _: &'a GlobalId,
        _: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        Box::pin(async { Err(Problem::core(stube_sdk::CoreProblem::NotFound)) })
    }
}

/// How often the waiters below look, and how long they look before they fail the test.
const POLL: std::time::Duration = std::time::Duration::from_millis(20);
const POLL_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// The module configuration of a test that does not look at Live Photo pairing: the setting is
/// on by default, and pairing queues jobs of its own that such a test would have to count.
pub(crate) fn pairing_off() -> serde_json::Value {
    serde_json::json!({"live_photos_pairing": false})
}

/// Waits until some backend of the test database is blocked on a lock while running a
/// statement that contains `fragment`, and panics after ten seconds, so a test that waits for a
/// lock never hangs.
pub(crate) async fn wait_for_lock_waiter(db: &Db, fragment: &str) {
    let deadline = tokio::time::Instant::now() + POLL_LIMIT;
    loop {
        let mut tx = db.instance_tx().await.unwrap();
        let waiting: Vec<String> = sqlx::query_scalar(
            "SELECT query FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap();
        if waiting.iter().any(|query| query.contains(fragment)) {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "no backend waited on a lock in a statement containing {fragment:?}: {waiting:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Waits until the gateway holds the idempotency key `key` for a request that has not
/// finished, and panics after ten seconds.
pub(crate) async fn wait_for_in_flight_key(db: &Db, key: &str) {
    let deadline = tokio::time::Instant::now() + POLL_LIMIT;
    loop {
        let mut tx = db.instance_tx().await.unwrap();
        let held: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.idempotency_keys \
             WHERE key_hash = sha256(convert_to($1, 'UTF8')) \
               AND state = 'in_flight' AND locked_until > now()",
        )
        .bind(key)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        if held > 0 {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the gateway never held the idempotency key {key:?} for a running request"
        );
        tokio::time::sleep(POLL).await;
    }
}
