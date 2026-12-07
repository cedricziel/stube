//! Reading blobs through a module handle (blob-storage tasks 6.1 and 6.2): the reference
//! check, the module boundary, and the resolved byte range.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::Arc;

use bytes::Bytes;
use common::Views;
use futures_util::StreamExt;
use object_store::memory::InMemory;
use stube_blobs::backend::Backend;
use stube_blobs::config::Quota;
use stube_blobs::handle::ModuleBlobs;
use stube_blobs::store::{BlobStore, StoreSettings};
use stube_blobs::usage::DefaultQuotas;
use stube_db::Db;
use stube_db::testing::TestDb;
use stube_sdk::principal::{Jti, PrincipalKind, Scopes};
use stube_sdk::{
    AccountId, BlobError, BlobHash, Blobs, ByteRange, ByteStream, GlobalId, Grant, HouseholdId,
    Principal, TxScope,
};
use uuid::Uuid;

const SETTINGS: StoreSettings = StoreSettings {
    max_size: 1 << 30,
    claim_ttl: std::time::Duration::from_secs(86_400),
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

    /// Stores `data` as `p`, claims it on the files module and references it from `owner`.
    async fn stored(&self, p: &Principal, data: &'static [u8], owner: &GlobalId) -> BlobHash {
        let scope = TxScope::from_principal(p).unwrap();
        let (meta, _) = self
            .blobs("files")
            .put(&scope, body(data), None, None)
            .await
            .unwrap();
        let mut tx = common::tx(self.db(), self.household).await;
        self.blobs("files")
            .reference(&mut tx, p, &meta.hash, owner, Grant::Claim, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        meta.hash
    }

    async fn read(
        &self,
        p: &Principal,
        owner: &GlobalId,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<(u64, Vec<u8>), BlobError> {
        let scope = TxScope::from_principal(p).unwrap();
        let read = self.blobs("files").read(&scope, owner, hash, range).await?;
        let mut body = Vec::new();
        let mut stream = read.body;
        while let Some(chunk) = stream.next().await {
            body.extend_from_slice(&chunk.map_err(|e| BlobError::Backend(e.to_string()))?);
        }
        Ok((read.meta.size, body))
    }
}

fn body(data: &'static [u8]) -> ByteStream {
    Box::pin(futures_util::stream::iter([Ok(Bytes::from_static(data))]))
}

fn file() -> GlobalId {
    GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap()
}

#[tokio::test]
async fn read_returns_the_stored_bytes_of_a_referenced_blob() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let owner = file();
    let hash = fx.stored(&m, b"hello blob", &owner).await;

    let (size, bytes) = fx.read(&m, &owner, &hash, ByteRange::Full).await.unwrap();

    assert_eq!(size, 10);
    assert_eq!(bytes, b"hello blob");
}

#[tokio::test]
async fn read_of_a_blob_the_owner_does_not_reference_is_not_found() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let owner = file();
    let hash = fx.stored(&m, b"hello blob", &owner).await;

    // Another object of the same module views nothing of this blob.
    let error = fx
        .read(&m, &file(), &hash, ByteRange::Full)
        .await
        .unwrap_err();

    assert_eq!(error, BlobError::NotFound);
}

#[tokio::test]
async fn reads_hold_no_lock_and_do_not_need_a_claim_once_referenced() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let owner = file();
    let hash = fx.stored(&m, b"shared", &owner).await;
    // The claim expires; the reference is what allows the read.
    let mut tx = common::tx(fx.db(), fx.household).await;
    sqlx::query("DELETE FROM core.blob_claims")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let (_, bytes) = fx.read(&m, &owner, &hash, ByteRange::Full).await.unwrap();

    assert_eq!(bytes, b"shared");
}

#[tokio::test]
async fn claim_alone_does_not_allow_a_module_read() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let hash = fx.stored(&m, b"claimed only", &file()).await;

    let error = fx
        .read(&m, &file(), &hash, ByteRange::Full)
        .await
        .unwrap_err();

    assert_eq!(error, BlobError::NotFound);
}

#[tokio::test]
async fn read_of_a_foreign_modules_owner_fails_foreign_owner() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let owner = file();
    let hash = fx.stored(&m, b"mine", &owner).await;

    let scope = TxScope::from_principal(&m).unwrap();
    let error = fx
        .blobs("photos")
        .read(&scope, &owner, &hash, ByteRange::Full)
        .await
        .unwrap_err();

    assert_eq!(error, BlobError::ForeignOwner);
}

#[tokio::test]
async fn range_read_selects_only_the_requested_bytes() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let owner = file();
    let hash = fx.stored(&m, b"0123456789", &owner).await;

    let (_, bounded) = fx
        .read(&m, &owner, &hash, ByteRange::Bounded { first: 2, last: 4 })
        .await
        .unwrap();
    assert_eq!(bounded, b"234");

    let (_, open) = fx
        .read(&m, &owner, &hash, ByteRange::StartingAt(7))
        .await
        .unwrap();
    assert_eq!(open, b"789");

    let (_, suffix) = fx
        .read(&m, &owner, &hash, ByteRange::Suffix(3))
        .await
        .unwrap();
    assert_eq!(suffix, b"789");
}

#[tokio::test]
async fn range_beyond_the_size_is_range_not_satisfiable() {
    let fx = Fixture::new().await;
    let m = fx.member();
    let owner = file();
    let hash = fx.stored(&m, b"0123456789", &owner).await;

    let error = fx
        .read(&m, &owner, &hash, ByteRange::StartingAt(10))
        .await
        .unwrap_err();

    assert_eq!(error, BlobError::RangeNotSatisfiable { size: 10 });
}
