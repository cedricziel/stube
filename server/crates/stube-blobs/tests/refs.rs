//! References, release and charges (blob-storage tasks 5.1 to 5.4): grants, the module
//! boundary, release ordering and the member oracle.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bytes::Bytes;
use common::Views;
use object_store::memory::InMemory;
use stube_blobs::api::BlobsApiHandle;
use stube_blobs::backend::Backend;
use stube_blobs::config::Quota;
use stube_blobs::handle::ModuleBlobs;
use stube_blobs::store::{BlobStore, StoreSettings};
use stube_blobs::usage::DefaultQuotas;
use stube_db::Db;
use stube_db::testing::TestDb;
use stube_sdk::principal::{Jti, PrincipalKind, Scopes};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{
    AccountId, BlobError, BlobHash, Blobs, ByteStream, GlobalId, Grant, HouseholdId, Principal,
    PutReceipt, TxScope,
};
use tokio::sync::Barrier;
use uuid::Uuid;

const SETTINGS: StoreSettings = StoreSettings {
    max_size: 1 << 30,
    claim_ttl: Duration::from_secs(86_400),
    upload_expiry: Duration::from_secs(86_400),
    gc_grace: Duration::from_secs(7 * 86_400),
    gc_delete: false,
    quotas: DefaultQuotas {
        household: Quota::Unlimited,
        account: Quota::Unlimited,
    },
};

struct Fixture {
    test_db: TestDb,
    store: BlobStore,
    views: Arc<Views>,
    household: HouseholdId,
    _staging: tempfile::TempDir,
}

impl Fixture {
    async fn new() -> Self {
        let test_db = common::migrated().await;
        let staging = tempfile::tempdir().unwrap();
        let backend = Backend::from_parts(Arc::new(InMemory::new()), staging.path().to_owned());
        let store = BlobStore::new(test_db.db().clone(), backend, SETTINGS);
        let household = common::household(test_db.db(), "H").await;
        Self {
            test_db,
            store,
            views: Views::none(),
            household,
            _staging: staging,
        }
    }

    fn db(&self) -> &Db {
        self.test_db.db()
    }

    fn blobs(&self, module: &'static str) -> ModuleBlobs {
        self.store.for_module(module, self.views.clone())
    }

    fn member(&self) -> Principal {
        Principal::mint(PrincipalKind::User, Jti::new("t"), Scopes::default())
            .with_account_id(AccountId::new())
            .with_household_id(self.household)
    }

    /// Uploads `data` as `p` (a claim and a charge for `p`'s account).
    async fn upload(&self, p: &Principal, data: &'static [u8]) -> BlobHash {
        let scope = TxScope::from_principal(p).unwrap();
        self.blobs("files")
            .put(&scope, body(data), None, None)
            .await
            .unwrap()
            .0
            .hash
    }

    /// Stores `data` from a job of `module`, returning its receipt.
    async fn put_job(&self, module: &'static str, data: &'static [u8]) -> PutReceipt {
        let scope = TxScope::for_job(self.household, "files.test");
        self.blobs(module)
            .put(&scope, body(data), None, None)
            .await
            .unwrap()
            .1
    }

    /// References `hash` from `owner` as `p` and commits.
    async fn reference(
        &self,
        p: &Principal,
        hash: &BlobHash,
        owner: &GlobalId,
        grant: Grant<'_>,
    ) -> Result<(), BlobError> {
        let mut tx = common::tx(self.db(), self.household).await;
        let result = self
            .blobs("files")
            .reference(&mut tx, p, hash, owner, grant, Some("a/b.txt"))
            .await;
        tx.commit().await.unwrap();
        result
    }

    /// Attaches `receipt` from a Files job and commits.
    async fn reference_scoped(
        &self,
        receipt: &PutReceipt,
        owner: &GlobalId,
    ) -> Result<(), BlobError> {
        let mut tx = common::tx(self.db(), self.household).await;
        let scope = TxScope::for_job(self.household, "files.index");
        let result = self
            .blobs("files")
            .reference_scoped(
                &mut tx,
                &scope,
                receipt.hash(),
                owner,
                receipt,
                Some("a/b.txt"),
            )
            .await;
        tx.commit().await.unwrap();
        result
    }

    /// Transfers `hash` from `source` to `target` using a job or event scope.
    async fn reference_from_scoped(
        &self,
        scope: &TxScope,
        hash: &BlobHash,
        source: &GlobalId,
        target: &GlobalId,
    ) -> Result<(), BlobError> {
        let mut tx = common::tx(self.db(), self.household).await;
        let result = self
            .blobs("files")
            .reference_from_scoped(&mut tx, scope, hash, source, target, Some("a/b.txt"))
            .await;
        tx.commit().await.unwrap();
        result
    }

    /// Runs `sql` with `$1` bound to `account` in the household and commits.
    async fn exec(&self, sql: &'static str, account: Uuid) {
        let mut tx = common::tx(self.db(), self.household).await;
        sqlx::query(sql)
            .bind(account)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn release(&self, owner: &GlobalId, hash: Option<&BlobHash>) -> u64 {
        let mut tx = common::tx(self.db(), self.household).await;
        let n = self
            .blobs("files")
            .release(&mut tx, owner, hash)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        n
    }

    async fn scalar<T>(&self, sql: &'static str) -> T
    where
        T: Send + Unpin + for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
    {
        let mut tx = common::tx(self.db(), self.household).await;
        let value = sqlx::query_scalar(sql).fetch_one(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
        value
    }

    /// The account's used bytes (0 without a usage row).
    async fn used(&self, p: &Principal) -> i64 {
        let mut tx = common::tx(self.db(), self.household).await;
        let used = sqlx::query_scalar(
            "SELECT coalesce(sum(used_bytes), 0)::bigint FROM core.storage_usage \
             WHERE account_id = $1",
        )
        .bind(p.account_id().unwrap().uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        used
    }

    async fn household_used(&self) -> i64 {
        self.scalar(
            "SELECT coalesce(sum(used_bytes), 0)::bigint FROM core.storage_usage \
             WHERE account_id IS NULL",
        )
        .await
    }

    async fn refs(&self) -> Vec<(Uuid, Option<String>)> {
        let mut tx = common::tx(self.db(), self.household).await;
        let rows = sqlx::query_as("SELECT owner_id, hint FROM core.blob_refs ORDER BY owner_id")
            .fetch_all(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        rows
    }
}

fn body(data: &'static [u8]) -> ByteStream {
    Box::pin(futures_util::stream::iter([Ok(Bytes::from_static(data))]))
}

fn file() -> GlobalId {
    GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap()
}

#[tokio::test]
async fn reference_with_claim_succeeds_in_callers_transaction() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let hash = fx.upload(&m, b"claimed").await;
    let owner = file();

    // Rolled back with the caller's transaction, it leaves nothing.
    let mut tx = common::tx(fx.db(), fx.household).await;
    fx.blobs("files")
        .reference(&mut tx, &m, &hash, &owner, Grant::Claim, None)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(fx.refs().await, []);

    fx.reference(&m, &hash, &owner, Grant::Claim).await.unwrap();
    assert_eq!(
        fx.refs().await,
        [(owner.uuid(), Some("a/b.txt".to_owned()))]
    );
    let unreferenced: bool = fx
        .scalar("SELECT unreferenced_since IS NULL FROM core.blobs")
        .await;
    assert!(unreferenced);
    // The uploader paid once, at upload; referencing does not charge again.
    assert_eq!(fx.used(&m).await, 7);
}

#[tokio::test]
async fn reference_via_viewable_object_charges_acting_account() {
    let fx = Fixture::new().await;
    let (m1, m2) = (fx.member(), fx.member());
    let hash = fx.upload(&m1, b"shared photo").await;
    let shared = file();
    fx.reference(&m1, &hash, &shared, Grant::Claim)
        .await
        .unwrap();
    fx.views.grant(&shared);

    let copy = file();
    fx.reference(&m2, &hash, &copy, Grant::Via(&shared))
        .await
        .unwrap();

    assert_eq!(fx.refs().await.len(), 2);
    assert_eq!(fx.used(&m2).await, 12);
    assert_eq!(fx.used(&m1).await, 12);
    assert_eq!(fx.household_used().await, 12);
}

#[tokio::test]
async fn reference_with_denied_grant_is_not_found() {
    let fx = Fixture::new().await;
    let (m1, m2) = (fx.member(), fx.member());
    let hash = fx.upload(&m1, b"private").await;
    let private = file();
    fx.reference(&m1, &hash, &private, Grant::Claim)
        .await
        .unwrap();
    let unknown = BlobHash::from_bytes([3; 32]);

    for (hash, grant) in [
        // M2 holds no claim, cannot view M1's file, or names a hash nobody has.
        (&hash, Grant::Claim),
        (&hash, Grant::Via(&private)),
        (&unknown, Grant::Claim),
        (&unknown, Grant::Via(&private)),
    ] {
        let error = fx.reference(&m2, hash, &file(), grant).await.unwrap_err();
        assert_eq!(error, BlobError::NotFound);
    }
    // A viewable object that does not reference the blob grants nothing either.
    let other = file();
    fx.views.grant(&other);
    let error = fx
        .reference(&m2, &hash, &file(), Grant::Via(&other))
        .await
        .unwrap_err();
    assert_eq!(error, BlobError::NotFound);
    assert_eq!(fx.used(&m2).await, 0);
}

#[tokio::test]
async fn reference_twice_keeps_one_row_with_latest_hint() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let hash = fx.upload(&m, b"renamed").await;
    let owner = file();
    fx.reference(&m, &hash, &owner, Grant::Claim).await.unwrap();

    let mut tx = common::tx(fx.db(), fx.household).await;
    fx.blobs("files")
        .reference(
            &mut tx,
            &m,
            &hash,
            &owner,
            Grant::Claim,
            Some("new/name.txt"),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        fx.refs().await,
        [(owner.uuid(), Some("new/name.txt".to_owned()))]
    );
    assert_eq!(fx.used(&m).await, 7);
}

#[tokio::test]
async fn reference_again_by_another_account_keeps_first_accounts_charge() {
    let fx = Fixture::new().await;
    let (m1, m2) = (fx.member(), fx.member());
    let hash = fx.upload(&m1, b"handed over").await;
    let owner = file();
    fx.reference(&m1, &hash, &owner, Grant::Claim)
        .await
        .unwrap();
    fx.views.grant(&owner);

    // M2 renames M1's file: the hint changes, the account paying for it does not.
    fx.reference(&m2, &hash, &owner, Grant::Via(&owner))
        .await
        .unwrap();
    let payer: Uuid = fx.scalar("SELECT account_id FROM core.blob_refs").await;
    assert_eq!(payer, m1.account_id().unwrap().uuid());
    assert_eq!(fx.used(&m2).await, 0);

    // Released with the claim gone, M1 stops paying.
    fx.exec(
        "UPDATE core.blob_claims SET expires_at = now() - interval '1 second' \
         WHERE account_id = $1",
        m1.account_id().unwrap().uuid(),
    )
    .await;
    assert_eq!(fx.release(&owner, None).await, 1);
    assert_eq!(fx.used(&m1).await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_references_of_unreferenced_blob_both_succeed() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let hash = fx.upload(&m, b"attached twice").await;

    let barrier = Arc::new(Barrier::new(2));
    let attaches = [file(), file()].map(|owner| {
        let (db, blobs, barrier, household, m, hash) = (
            fx.db().clone(),
            fx.blobs("files"),
            Arc::clone(&barrier),
            fx.household,
            m.clone(),
            hash,
        );
        tokio::spawn(async move {
            let mut tx = common::tx(&db, household).await;
            barrier.wait().await;
            let result = blobs
                .reference(&mut tx, &m, &hash, &owner, Grant::Claim, None)
                .await;
            // Hold the row lock a moment, so the other attach has to wait for it.
            tokio::time::sleep(Duration::from_millis(50)).await;
            tx.commit().await.unwrap();
            result
        })
    });
    for attach in attaches {
        attach.await.unwrap().unwrap();
    }
    assert_eq!(fx.refs().await.len(), 2);
}

#[tokio::test]
async fn reference_stores_long_or_nul_hint_cleaned() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let hash = fx.upload(&m, b"deep path").await;
    let hint = format!("a\0b/{}", "x".repeat(2000));

    let mut tx = common::tx(fx.db(), fx.household).await;
    fx.blobs("files")
        .reference(&mut tx, &m, &hash, &file(), Grant::Claim, Some(&hint))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let stored = fx.refs().await.remove(0).1.unwrap();
    assert_eq!(stored.chars().count(), 1024);
    assert!(stored.starts_with("a_b/x"));
}

#[tokio::test]
async fn reference_via_past_account_quota_fails_and_changes_nothing() {
    let fx = Fixture::new().await;
    let (m1, m2) = (fx.member(), fx.member());
    let hash = fx.upload(&m1, b"shared photo").await;
    let shared = file();
    fx.reference(&m1, &hash, &shared, Grant::Claim)
        .await
        .unwrap();
    fx.views.grant(&shared);
    fx.exec(
        "INSERT INTO core.storage_quotas (household_id, account_id, limit_bytes, updated_by) \
         SELECT household_id, $1, 5, $1 FROM core.blobs",
        m2.account_id().unwrap().uuid(),
    )
    .await;

    let error = fx
        .reference(&m2, &hash, &file(), Grant::Via(&shared))
        .await
        .unwrap_err();

    assert_eq!(
        error,
        BlobError::InsufficientStorage {
            scope: stube_sdk::QuotaScope::Account
        }
    );
    assert_eq!(fx.refs().await.len(), 1);
    assert_eq!(fx.used(&m2).await, 0);
}

#[tokio::test]
async fn reference_and_read_with_foreign_module_owner_fail_foreign_owner() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let hash = fx.upload(&m, b"mine").await;
    let photo = GlobalId::from_parts("photos", "asset", Uuid::now_v7()).unwrap();

    let error = fx
        .reference(&m, &hash, &photo, Grant::Claim)
        .await
        .unwrap_err();
    assert_eq!(error, BlobError::ForeignOwner);

    let mut tx = common::tx(fx.db(), fx.household).await;
    let blobs = fx.blobs("files");
    let error = blobs.release(&mut tx, &photo, None).await.unwrap_err();
    assert_eq!(error, BlobError::ForeignOwner);
    tx.commit().await.unwrap();

    let scope = TxScope::from_principal(&m).unwrap();
    let error = blobs
        .read(&scope, &photo, &hash, stube_sdk::ByteRange::Full)
        .await
        .unwrap_err();
    assert_eq!(error, BlobError::ForeignOwner);
}

#[tokio::test]
async fn receipt_from_other_module_handle_is_rejected() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let receipt = fx.put_job("photos", b"thumbnail").await;

    let error = fx
        .reference(&m, receipt.hash(), &file(), Grant::Receipt(&receipt))
        .await
        .unwrap_err();
    assert_eq!(error, BlobError::NotFound);

    // The handle that minted it may use it.
    let own = fx.put_job("files", b"thumbnail").await;
    fx.reference(&m, own.hash(), &file(), Grant::Receipt(&own))
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_release_of_last_two_references_marks_blob_unreferenced() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let hash = fx.upload(&m, b"last two").await;
    let (a, b) = (file(), file());
    fx.reference(&m, &hash, &a, Grant::Claim).await.unwrap();
    fx.reference(&m, &hash, &b, Grant::Claim).await.unwrap();

    let barrier = Arc::new(Barrier::new(2));
    let releases = [a, b].map(|owner| {
        let (db, blobs, barrier, household) = (
            fx.db().clone(),
            fx.blobs("files"),
            Arc::clone(&barrier),
            fx.household,
        );
        tokio::spawn(async move {
            let mut tx = common::tx(&db, household).await;
            barrier.wait().await;
            let released = blobs.release(&mut tx, &owner, None).await.unwrap();
            tx.commit().await.unwrap();
            released
        })
    });
    for release in releases {
        assert_eq!(release.await.unwrap(), 1);
    }

    let unreferenced: bool = fx
        .scalar("SELECT unreferenced_since IS NOT NULL FROM core.blobs")
        .await;
    assert!(unreferenced);
}

#[tokio::test]
async fn release_drops_charge_only_when_account_has_no_ref_or_claim() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let hash = fx.upload(&m, b"twice held").await;
    let (a, b) = (file(), file());
    fx.reference(&m, &hash, &a, Grant::Claim).await.unwrap();
    fx.reference(&m, &hash, &b, Grant::Claim).await.unwrap();

    // The upload's claim is still valid: releasing everything keeps the charge.
    assert_eq!(fx.release(&a, Some(&hash)).await, 1);
    assert_eq!(fx.release(&b, None).await, 1);
    assert_eq!(fx.used(&m).await, 10);

    // With the claim expired, one remaining reference still keeps it.
    fx.reference(&m, &hash, &a, Grant::Claim).await.unwrap();
    fx.reference(&m, &hash, &b, Grant::Claim).await.unwrap();
    let mut tx = common::tx(fx.db(), fx.household).await;
    sqlx::query("UPDATE core.blob_claims SET expires_at = now() - interval '1 second'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    fx.release(&a, None).await;
    assert_eq!(fx.used(&m).await, 10);

    // The last one drops the charge and the account's usage.
    fx.release(&b, None).await;
    assert_eq!(fx.used(&m).await, 0);
    let charges: i64 = fx.scalar("SELECT count(*) FROM core.blob_charges").await;
    assert_eq!(charges, 0);
    // Physical usage stays until GC deletes the bytes.
    assert_eq!(fx.household_used().await, 10);
}

#[tokio::test]
async fn release_rolled_back_with_caller_transaction_keeps_reference() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let hash = fx.upload(&m, b"kept").await;
    let owner = file();
    fx.reference(&m, &hash, &owner, Grant::Claim).await.unwrap();

    let mut tx = common::tx(fx.db(), fx.household).await;
    let n = fx
        .blobs("files")
        .release(&mut tx, &owner, None)
        .await
        .unwrap();
    tx.rollback().await.unwrap();

    assert_eq!(n, 1);
    assert_eq!(fx.refs().await.len(), 1);
    let referenced: bool = fx
        .scalar("SELECT unreferenced_since IS NULL FROM core.blobs")
        .await;
    assert!(referenced);
}

#[tokio::test]
async fn dedup_upload_charges_uploader_like_new_content() {
    let fx = Fixture::new().await;
    let (m1, m2) = (fx.member(), fx.member());
    fx.upload(&m1, b"fifty mebibytes, roughly").await;
    let before = fx.household_used().await;

    // M2 uploads bytes M1 already holds privately: M2's usage grows exactly as for new
    // content, so it reveals nothing about M1.
    fx.upload(&m2, b"fifty mebibytes, roughly").await;

    assert_eq!(fx.used(&m2).await, 24);
    assert_eq!(fx.used(&m1).await, 24);
    assert_eq!(fx.household_used().await, before);
}

#[tokio::test]
async fn reference_grant_checks_are_constant_count() {
    let fx = Fixture::new().await;
    let (m1, m2) = (fx.member(), fx.member());
    let probe = file();

    // The same denied attach costs one authorization check whether the blob has no
    // owner, one owner or many, or does not exist.
    let mut counts = Vec::new();
    for owners in [0, 1, 5] {
        let data: &'static [u8] = match owners {
            0 => b"zero owners",
            1 => b"one owner",
            _ => b"five owners",
        };
        let hash = fx.upload(&m1, data).await;
        for _ in 0..owners {
            fx.reference(&m1, &hash, &file(), Grant::Claim)
                .await
                .unwrap();
        }
        let before = fx.views.checks();
        let error = fx
            .reference(&m2, &hash, &file(), Grant::Via(&probe))
            .await
            .unwrap_err();
        assert_eq!(error, BlobError::NotFound);
        counts.push(fx.views.checks() - before);
    }
    let before = fx.views.checks();
    let unknown = BlobHash::from_bytes([1; 32]);
    let error = fx
        .reference(&m2, &unknown, &file(), Grant::Via(&probe))
        .await
        .unwrap_err();
    assert_eq!(error, BlobError::NotFound);
    counts.push(fx.views.checks() - before);

    assert_eq!(counts, [1, 1, 1, 1]);
}

#[tokio::test]
async fn job_put_then_reference_scoped_charges_household() {
    let fx = Fixture::new().await;
    let receipt = fx.put_job("files", b"preview bytes").await;
    let owner = file();

    fx.reference_scoped(&receipt, &owner).await.unwrap();

    let (account, hint): (Option<Uuid>, Option<String>) = {
        let mut tx = common::tx(fx.db(), fx.household).await;
        let row = sqlx::query_as("SELECT account_id, hint FROM core.blob_refs WHERE owner_id = $1")
            .bind(owner.uuid())
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        row
    };
    assert_eq!(account, None, "the household pays, not an account");
    assert_eq!(hint.as_deref(), Some("a/b.txt"));
    let charges: i64 = fx
        .scalar("SELECT count(*)::bigint FROM core.blob_charges")
        .await;
    assert_eq!(charges, 0);
    assert!(fx.household_used().await >= 13);
}

#[tokio::test]
async fn reference_scoped_with_foreign_receipt_is_not_found() {
    let fx = Fixture::new().await;
    let receipt = fx.put_job("photos", b"photos derivative").await;
    let owner = file();

    let error = fx.reference_scoped(&receipt, &owner).await.unwrap_err();

    assert_eq!(error, BlobError::NotFound);
    assert!(fx.refs().await.is_empty(), "nothing is attached");
}

#[tokio::test]
async fn retried_job_reference_is_idempotent() {
    let fx = Fixture::new().await;
    let receipt = fx.put_job("files", b"preview bytes").await;
    let owner = file();

    fx.reference_scoped(&receipt, &owner).await.unwrap();
    fx.reference_scoped(&receipt, &owner).await.unwrap();

    assert_eq!(fx.refs().await.len(), 1);
}

#[tokio::test]
async fn job_reference_transfer_reuses_existing_reference_and_is_idempotent() {
    let fx = Fixture::new().await;
    let scope = TxScope::for_job(fx.household, "files.copy-tree");
    let receipt = fx.put_job("files", b"copied once").await;
    let source = file();
    let target = file();
    fx.reference_scoped(&receipt, &source).await.unwrap();

    fx.reference_from_scoped(&scope, receipt.hash(), &source, &target)
        .await
        .unwrap();
    fx.reference_from_scoped(&scope, receipt.hash(), &source, &target)
        .await
        .unwrap();
    let event_target = file();
    let event_scope = TxScope::for_event(fx.household, "files.file.created");
    fx.reference_from_scoped(&event_scope, receipt.hash(), &source, &event_target)
        .await
        .unwrap();

    assert_eq!(fx.refs().await.len(), 3);
    let household_charge: i64 = fx
        .scalar("SELECT used_bytes FROM core.storage_usage WHERE account_id IS NULL")
        .await;
    assert_eq!(household_charge, 11);
}

#[tokio::test]
async fn job_reference_transfer_requires_source_reference() {
    let fx = Fixture::new().await;
    let scope = TxScope::for_job(fx.household, "files.copy-tree");
    let receipt = fx.put_job("files", b"unattached").await;

    let error = fx
        .reference_from_scoped(&scope, receipt.hash(), &file(), &file())
        .await
        .unwrap_err();

    assert_eq!(error, BlobError::NotFound);
    assert_eq!(fx.refs().await, []);
}

#[tokio::test]
async fn job_reference_transfer_rejects_request_and_foreign_household_scopes() {
    let fx = Fixture::new().await;
    let receipt = fx.put_job("files", b"scoped").await;
    let source = file();
    let target = file();
    fx.reference_scoped(&receipt, &source).await.unwrap();
    let request = TxScope::from_principal(&fx.member()).unwrap();
    let foreign_household = common::household(fx.db(), "Other").await;

    for scope in [
        request,
        TxScope::for_job(foreign_household, "files.copy-tree"),
    ] {
        let error = fx
            .reference_from_scoped(&scope, receipt.hash(), &source, &target)
            .await
            .unwrap_err();
        assert_eq!(error, BlobError::NotFound);
    }
    assert_eq!(fx.refs().await.len(), 1);
}

#[tokio::test]
async fn job_reference_transfer_rejects_foreign_module_owners() {
    let fx = Fixture::new().await;
    let scope = TxScope::for_job(fx.household, "files.copy-tree");
    let receipt = fx.put_job("files", b"private").await;
    let source = file();
    let target = file();
    fx.reference_scoped(&receipt, &source).await.unwrap();
    let foreign = GlobalId::from_parts("photos", "photo", Uuid::now_v7()).unwrap();

    for (source, target) in [(&foreign, &target), (&source, &foreign)] {
        let error = fx
            .reference_from_scoped(&scope, receipt.hash(), source, target)
            .await
            .unwrap_err();
        assert_eq!(error, BlobError::ForeignOwner);
    }
    assert_eq!(fx.refs().await.len(), 1);
}

#[tokio::test]
async fn a_purge_keeps_references_written_later_in_an_older_transaction() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let hash = fx.upload(&m, b"kept").await;
    let [stale, renewed, added] = [file(), file(), file()];
    for owner in [&stale, &renewed] {
        fx.reference(&m, &hash, owner, Grant::Claim).await.unwrap();
    }
    // Began before the purge, as a request that is still running can.
    let mut old = common::tx(fx.db(), fx.household).await;
    // The purge event's `created_at`; the module is on again from here.
    let purged_at: time::OffsetDateTime = fx.scalar("SELECT now()").await;

    let blobs = fx.blobs("files");
    for owner in [&renewed, &added] {
        blobs
            .reference(&mut old, &m, &hash, owner, Grant::Claim, None)
            .await
            .unwrap();
    }
    old.commit().await.unwrap();

    let handle = BlobsApiHandle::default();
    handle.set(fx.store.clone());
    let scope = TxScope::for_job(fx.household, "files.test");
    handle
        .release_module_batch(&scope, "files", purged_at)
        .await
        .unwrap();
    let mut owners: Vec<Uuid> = fx
        .refs()
        .await
        .into_iter()
        .map(|(owner, _)| owner)
        .collect();
    owners.sort_unstable();
    assert_eq!(owners, [renewed.uuid(), added.uuid()]);
}

/// A release that frees several accounts' charges locks their usage rows by account ID,
/// so two such releases cannot each hold the row the other waits for.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn release_locks_account_usage_in_account_order() {
    let fx = Fixture::new().await;
    // Version 7 IDs: `first` sorts before `second`. `second` uploads first, so its usage
    // row also comes first in the table.
    let (first, second) = (fx.member(), fx.member());
    let theirs = fx.upload(&second, b"of the second").await;
    let ours = fx.upload(&first, b"of the first").await;
    let owner = file();
    fx.reference(&second, &theirs, &owner, Grant::Claim)
        .await
        .unwrap();
    fx.reference(&first, &ours, &owner, Grant::Claim)
        .await
        .unwrap();
    let mut tx = common::tx(fx.db(), fx.household).await;
    sqlx::query("UPDATE core.blob_claims SET expires_at = now() - interval '1 second'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let lock = "SELECT 1 FROM core.storage_usage WHERE account_id = $1 FOR NO KEY UPDATE NOWAIT";
    let mut holder = common::tx(fx.db(), fx.household).await;
    sqlx::query(lock)
        .bind(first.account_id().unwrap().uuid())
        .execute(holder.conn())
        .await
        .unwrap();
    let (db, blobs, household) = (fx.db().clone(), fx.blobs("files"), fx.household);
    let release = tokio::spawn(async move {
        let mut tx = common::tx(&db, household).await;
        let released = blobs.release(&mut tx, &owner, None).await.unwrap();
        tx.commit().await.unwrap();
        released
    });
    // Until the release waits for the row held above.
    loop {
        let waiting: i64 = fx
            .scalar("SELECT count(*) FROM pg_locks WHERE NOT granted")
            .await;
        if waiting > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    // It must not hold the later account's row meanwhile.
    let second_row = sqlx::query(lock)
        .bind(second.account_id().unwrap().uuid())
        .execute(holder.conn())
        .await;
    assert!(second_row.is_ok(), "{second_row:?}");
    holder.commit().await.unwrap();
    assert_eq!(release.await.unwrap(), 2);
    assert_eq!((fx.used(&first).await, fx.used(&second).await), (0, 0));
}

/// Lets every claim run out.
async fn lapse(fx: &Fixture) {
    let mut tx = common::tx(fx.db(), fx.household).await;
    sqlx::query("UPDATE core.blob_claims SET expires_at = clock_timestamp()")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn claims(fx: &Fixture) -> i64 {
    fx.scalar("SELECT count(*) FROM core.blob_claims").await
}

#[tokio::test]
async fn expired_claim_drops_charge_without_reference() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let kept = fx.upload(&m, b"in a file").await;
    let owner = file();
    fx.reference(&m, &kept, &owner, Grant::Claim).await.unwrap();
    fx.upload(&m, b"never used").await;
    lapse(&fx).await;
    fx.upload(&m, b"just sent").await;

    assert_eq!(fx.store.expire_claims().await.unwrap(), 2);

    // The referenced blob and the one with a valid claim are still paid for.
    assert_eq!(claims(&fx).await, 1);
    assert_eq!(fx.used(&m).await, 9 + 9);
    assert_eq!(fx.refs().await.len(), 1);
    // Blobs are the garbage collection's to delete, and the household pays until then.
    assert_eq!(fx.household_used().await, 9 + 10 + 9);
    let blobs: i64 = fx
        .scalar("SELECT count(*) FROM core.blobs WHERE state = 'present'")
        .await;
    assert_eq!(blobs, 3);
    assert_eq!(fx.store.expire_claims().await.unwrap(), 0);
}

#[tokio::test]
async fn an_expired_claim_ends_only_its_own_accounts_charge() {
    let fx = Fixture::new().await;
    let (m1, m2, m3) = (fx.member(), fx.member(), fx.member());
    let hash = fx.upload(&m1, b"the same photo").await;
    fx.upload(&m2, b"the same photo").await;
    fx.upload(&m3, b"the same photo").await;
    let owner = file();
    fx.reference(&m1, &hash, &owner, Grant::Claim)
        .await
        .unwrap();
    for lapsed in [&m1, &m2] {
        fx.exec(
            "UPDATE core.blob_claims SET expires_at = now() WHERE account_id = $1",
            lapsed.account_id().unwrap().uuid(),
        )
        .await;
    }

    assert_eq!(fx.store.expire_claims().await.unwrap(), 2);

    assert_eq!(fx.used(&m1).await, 14, "holds a reference");
    assert_eq!(fx.used(&m2).await, 0, "held only the lapsed claim");
    assert_eq!(fx.used(&m3).await, 14, "holds a valid claim");
    assert_eq!(fx.household_used().await, 14);
    // The third account can still use its claim.
    fx.reference(&m3, &hash, &file(), Grant::Claim)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_claim_that_expires_while_its_blob_is_being_referenced_keeps_the_photo() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let hash = fx.upload(&m, b"a photo").await;
    let owner = file();
    let mut creating = common::tx(fx.db(), fx.household).await;
    fx.blobs("files")
        .reference(&mut creating, &m, &hash, &owner, Grant::Claim, None)
        .await
        .unwrap();
    lapse(&fx).await;

    // The reference is not committed yet: nobody can say whether the charge ends.
    assert_eq!(fx.store.expire_claims().await.unwrap(), 0);
    assert_eq!(claims(&fx).await, 1);

    creating.commit().await.unwrap();
    assert_eq!(fx.store.expire_claims().await.unwrap(), 1);
    assert_eq!(fx.refs().await.len(), 1);
    assert_eq!(fx.used(&m).await, 7);
    let referenced: bool = fx
        .scalar("SELECT unreferenced_since IS NULL FROM core.blobs")
        .await;
    assert!(referenced);
}

#[tokio::test]
async fn a_claim_that_expires_just_before_its_blob_is_referenced_refuses_the_reference() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let hash = fx.upload(&m, b"a photo").await;
    // The claim is still valid when this transaction starts, and by its clock stays so.
    let mut creating = common::tx(fx.db(), fx.household).await;
    lapse(&fx).await;
    let valid: bool = sqlx::query_scalar("SELECT expires_at > now() FROM core.blob_claims")
        .fetch_one(creating.conn())
        .await
        .unwrap();
    assert!(valid);
    assert_eq!(fx.store.expire_claims().await.unwrap(), 1);

    let result = fx
        .blobs("files")
        .reference(&mut creating, &m, &hash, &file(), Grant::Claim, None)
        .await;
    creating.commit().await.unwrap();

    assert!(matches!(result, Err(BlobError::NotFound)), "{result:?}");
    assert_eq!(fx.refs().await.len(), 0);
    assert_eq!(fx.used(&m).await, 0);
}

/// A phone that sent the bytes and comes back a day later: the server says it has to send
/// them again, and once it has, the photo is there.
#[tokio::test]
async fn a_photo_registered_after_its_claim_expired_is_sent_again() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let scope = TxScope::from_principal(&m).unwrap();
    let account = m.account_id().unwrap();
    let hash = fx.upload(&m, b"a photo").await;
    lapse(&fx).await;
    fx.store.expire_claims().await.unwrap();

    let owner = file();
    let late = fx.reference(&m, &hash, &owner, Grant::Claim).await;
    assert!(matches!(late, Err(BlobError::NotFound)), "{late:?}");
    let held = fx.store.check(&scope, account, &[hash]).await.unwrap();
    assert!(held.is_empty(), "the check must ask for the bytes");

    assert_eq!(fx.upload(&m, b"a photo").await, hash);
    fx.reference(&m, &hash, &owner, Grant::Claim).await.unwrap();

    assert_eq!(fx.refs().await.len(), 1);
    assert_eq!(fx.used(&m).await, 7);
    assert_eq!(fx.household_used().await, 7);
}

#[tokio::test]
async fn claims_whose_accounts_usage_is_locked_stay_for_the_next_run() {
    let fx = Fixture::new().await;
    let m = fx.member();
    fx.upload(&m, b"a photo").await;
    lapse(&fx).await;
    let mut request = common::tx(fx.db(), fx.household).await;
    sqlx::query("SELECT 1 FROM core.storage_usage FOR NO KEY UPDATE")
        .execute(request.conn())
        .await
        .unwrap();

    let result = fx.store.expire_claims().await;

    assert!(matches!(result, Err(BlobError::Backend(_))), "{result:?}");
    // The request that held the row is not the one that failed.
    request.commit().await.unwrap();
    assert_eq!(claims(&fx).await, 1);
    assert_eq!(fx.used(&m).await, 7);
    assert_eq!(fx.store.expire_claims().await.unwrap(), 1);
    assert_eq!(fx.used(&m).await, 0);
}

#[tokio::test]
async fn a_long_list_of_expired_claims_goes_in_one_run() {
    let fx = Fixture::new().await;
    let m = fx.member();
    fx.exec(
        "WITH b AS ( \
           INSERT INTO core.blobs (household_id, hash, size, sha256, state) \
           SELECT h.id, sha256(n::text::bytea), 1, sha256(n::text::bytea), 'present' \
             FROM core.households h, generate_series(1, 1001) n \
           RETURNING household_id, hash), \
         c AS ( \
           INSERT INTO core.blob_charges SELECT household_id, hash, $1 FROM b), \
         u AS ( \
           INSERT INTO core.storage_usage (household_id, account_id, used_bytes) \
           SELECT household_id, $1, count(*) FROM b GROUP BY household_id) \
         INSERT INTO core.blob_claims (household_id, hash, account_id, expires_at) \
         SELECT household_id, hash, $1, now() FROM b",
        m.account_id().unwrap().uuid(),
    )
    .await;

    assert_eq!(fx.store.expire_claims().await.unwrap(), 1001);

    assert_eq!(fx.used(&m).await, 0);
}

#[tokio::test]
async fn retention_charges_only_the_authorized_owner() {
    let fx = Fixture::new().await;
    let (writer, owner) = (fx.member(), fx.member());
    let account = owner.account_id().unwrap();
    let creator = fx.member();
    let hash = fx.upload(&creator, b"budget").await;
    let source = file();
    let target = file();
    let blobs = fx.blobs("files");
    let mut tx = common::tx(fx.db(), fx.household).await;

    fx.views.set_owner(account);
    let missing = file();
    fx.views.grant(&missing);
    assert!(matches!(
        blobs
            .retain(&mut tx, &writer, &hash, &missing, &target, account)
            .await,
        Err(BlobError::NotFound)
    ));
    tx.rollback().await.unwrap();

    fx.reference(&creator, &hash, &source, Grant::Claim)
        .await
        .unwrap();
    let mut tx = common::tx(fx.db(), fx.household).await;
    let wrong = writer.account_id().unwrap();
    assert!(matches!(
        blobs
            .retain(&mut tx, &writer, &hash, &source, &target, account)
            .await,
        Err(BlobError::NotFound)
    ));
    fx.views.grant(&source);
    fx.views.hide_from_owner(true);
    assert!(matches!(
        blobs
            .retain(&mut tx, &writer, &hash, &source, &target, account)
            .await,
        Err(BlobError::NotFound)
    ));
    fx.views.hide_from_owner(false);
    assert!(matches!(
        blobs
            .retain(&mut tx, &writer, &hash, &source, &target, wrong)
            .await,
        Err(BlobError::NotFound)
    ));
    let meta = blobs
        .retain(&mut tx, &writer, &hash, &source, &target, account)
        .await
        .unwrap();
    assert_eq!(meta.size, 6);
    assert!(matches!(
        blobs
            .retain(&mut tx, &writer, &hash, &source, &target, account)
            .await,
        Err(BlobError::NotFound)
    ));
    tx.commit().await.unwrap();
    assert_eq!(fx.used(&owner).await, 6);
    let held = fx
        .store
        .check(&TxScope::from_principal(&writer).unwrap(), wrong, &[hash])
        .await
        .unwrap();
    assert_eq!(held, Vec::new());
}

#[tokio::test]
async fn keep_charges_the_actor_and_grants_no_claim() {
    let fx = Fixture::new().await;
    let (creator, editor) = (fx.member(), fx.member());
    let hash = fx.upload(&creator, b"budget").await;
    let (source, target) = (file(), file());
    let blobs = fx.blobs("files");
    fx.reference(&creator, &hash, &source, Grant::Claim)
        .await
        .unwrap();

    let mut tx = common::tx(fx.db(), fx.household).await;
    assert!(matches!(
        blobs.keep(&mut tx, &editor, &hash, &source, &target).await,
        Err(BlobError::NotFound)
    ));
    fx.views.grant(&source);
    assert!(matches!(
        blobs.keep(&mut tx, &editor, &hash, &file(), &target).await,
        Err(BlobError::NotFound)
    ));
    blobs
        .keep(&mut tx, &editor, &hash, &source, &target)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(fx.used(&editor).await, 6);
    let held = |p: &Principal| {
        let (scope, account) = (TxScope::from_principal(p).unwrap(), p.account_id().unwrap());
        let store = fx.store.clone();
        async move { store.check(&scope, account, &[hash]).await.unwrap() }
    };
    assert_eq!(held(&editor).await, Vec::new(), "paying is not holding");

    assert_eq!(fx.release(&target, None).await, 1);
    assert_eq!(fx.used(&editor).await, 0);
    assert_eq!(held(&editor).await, Vec::new());
}

#[tokio::test]
async fn keep_past_the_actors_quota_fails_and_changes_nothing() {
    let fx = Fixture::new().await;
    let (creator, editor) = (fx.member(), fx.member());
    let hash = fx.upload(&creator, b"budget").await;
    let (source, target) = (file(), file());
    fx.reference(&creator, &hash, &source, Grant::Claim)
        .await
        .unwrap();
    fx.views.grant(&source);
    fx.exec(
        "INSERT INTO core.storage_quotas (household_id, account_id, limit_bytes, updated_by) \
         SELECT household_id, $1, 5, $1 FROM core.blobs",
        editor.account_id().unwrap().uuid(),
    )
    .await;

    let mut tx = common::tx(fx.db(), fx.household).await;
    assert!(matches!(
        fx.blobs("files")
            .keep(&mut tx, &editor, &hash, &source, &target)
            .await,
        Err(BlobError::InsufficientStorage {
            scope: stube_sdk::QuotaScope::Account
        })
    ));
    tx.commit().await.unwrap();
    assert_eq!(fx.used(&editor).await, 0);
    assert_eq!(fx.refs().await.len(), 1);
}

/// Whether another transaction waits for `tx`.
async fn waited_for(tx: &mut HouseholdTx) -> bool {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pg_locks \
         WHERE NOT granted AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap()
}

/// Two saves that meet, always in the same order: the second begins once the first has
/// attached its new content, and the first goes on once the second did too or waits for it.
#[derive(Default)]
struct Meeting(AtomicUsize);

impl Meeting {
    /// Puts `new` in place of `old` in `owner`, as a save of a file does.
    async fn save(
        &self,
        fx: &Fixture,
        p: &Principal,
        owner: &GlobalId,
        new: &PutReceipt,
        old: Option<&BlobHash>,
    ) -> Result<(), BlobError> {
        let blobs = fx.blobs("files");
        let mut tx = common::tx(fx.db(), fx.household).await;
        let grant = Grant::Receipt(new);
        let contents: Vec<BlobHash> = old.into_iter().chain([new.hash()]).copied().collect();
        blobs.lock(&mut tx, &contents).await?;
        blobs
            .reference(&mut tx, p, new.hash(), owner, grant, None)
            .await?;
        self.0.fetch_add(1, Ordering::SeqCst);
        while self.0.load(Ordering::SeqCst) < 2 {
            if waited_for(&mut tx).await {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        if let Some(old) = old {
            assert_eq!(blobs.release(&mut tx, owner, Some(old)).await?, 1);
        }
        tx.commit().await.unwrap();
        Ok(())
    }

    /// Both must end well. PostgreSQL would end one of them with `deadlock detected`.
    async fn both(
        &self,
        first: impl Future<Output = Result<(), BlobError>>,
        second: impl Future<Output = Result<(), BlobError>>,
    ) {
        let second = async {
            while self.0.load(Ordering::SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            second.await
        };
        let met = async { tokio::join!(first, second) };
        let (first, second) = tokio::time::timeout(Duration::from_secs(20), met)
            .await
            .unwrap();
        assert!(first.is_ok() && second.is_ok(), "{first:?} {second:?}");
    }
}

/// One file goes from X to Y while another goes from Y to X.
#[tokio::test]
async fn two_saves_that_swap_their_contents_both_end() {
    let fx = Fixture::new().await;
    let member = fx.member();
    let text_x = fx.put_job("files", b"text x").await;
    let text_y = fx.put_job("files", b"text y").await;
    let (first_file, second_file) = (file(), file());
    for (receipt, owner) in [(&text_x, &first_file), (&text_y, &second_file)] {
        fx.reference(&member, receipt.hash(), owner, Grant::Receipt(receipt))
            .await
            .unwrap();
    }

    let meeting = Meeting::default();
    let first = meeting.save(&fx, &member, &first_file, &text_y, Some(text_x.hash()));
    let second = meeting.save(&fx, &member, &second_file, &text_x, Some(text_y.hash()));
    meeting.both(first, second).await;

    assert_eq!(fx.refs().await.len(), 2);
}

/// A rename locks the contents of all its notes, and each of its saves asks for some again.
#[tokio::test]
async fn contents_already_locked_are_not_waited_for() {
    let fx = Fixture::new().await;
    let blobs = fx.blobs("files");
    let x = *fx.put_job("files", b"text x").await.hash();
    let y = *fx.put_job("files", b"text y").await.hash();
    let mut tx = common::tx(fx.db(), fx.household).await;
    blobs.lock(&mut tx, &[x, y]).await.unwrap();

    let other = async {
        let mut other = common::tx(fx.db(), fx.household).await;
        blobs.lock(&mut other, &[x]).await.unwrap();
        other.commit().await.unwrap();
    };
    let again = async {
        while !waited_for(&mut tx).await {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        sqlx::query("SET LOCAL lock_timeout = '1ms'")
            .execute(tx.conn())
            .await
            .unwrap();
        blobs.lock(&mut tx, &[x]).await.unwrap();
        blobs.lock(&mut tx, &[y, x]).await.unwrap();
        assert!(waited_for(&mut tx).await, "the other one still waits");
        tx.commit().await.unwrap();
    };
    let met = async { tokio::join!(other, again) };
    tokio::time::timeout(Duration::from_secs(20), met)
        .await
        .unwrap();
}

/// A member replaces the text X of somebody else's file, and adds a file with the text X.
/// Both charge that member.
#[tokio::test]
async fn a_save_and_a_new_file_with_the_old_content_both_end() {
    let fx = Fixture::new().await;
    let (author, member) = (fx.member(), fx.member());
    let text_x = fx.put_job("files", b"text x").await;
    let text_y = fx.put_job("files", b"text y").await;
    let (first_file, second_file) = (file(), file());
    fx.reference(&author, text_x.hash(), &first_file, Grant::Receipt(&text_x))
        .await
        .unwrap();

    let meeting = Meeting::default();
    let first = meeting.save(&fx, &member, &first_file, &text_y, Some(text_x.hash()));
    let second = meeting.save(&fx, &member, &second_file, &text_x, None);
    meeting.both(first, second).await;

    assert_eq!(fx.refs().await.len(), 2);
    assert_eq!((fx.used(&author).await, fx.used(&member).await), (0, 12));
}
