//! The [`Blobs`] service each module gets: the store, bound to the module's id.

use std::sync::Arc;

use stube_sdk::authz::{Authz, ObjectRef};
use stube_sdk::scope::{Actor, HouseholdTx, TxScope};
use stube_sdk::{
    AccountId, BlobError, BlobHash, BlobMeta, BlobRead, Blobs, BoxFuture, ByteRange, ByteStream,
    GlobalId, Grant, HouseholdId, Principal, PutReceipt, StorageSpace,
};
use uuid::Uuid;

use futures_util::StreamExt;

use crate::refs;
use crate::reservation::Reservation;
use crate::staging::{StageError, Staged, StagedWriter, staging_path};
use crate::store::BlobStore;
use crate::usage::DefaultQuotas;

/// The blob store as module `module` sees it, checking `Grant::Via` with `authz`.
#[derive(Clone)]
pub struct ModuleBlobs {
    store: BlobStore,
    module: &'static str,
    authz: Arc<dyn Authz>,
}

impl std::fmt::Debug for ModuleBlobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModuleBlobs")
            .field("module", &self.module)
            .finish_non_exhaustive()
    }
}

impl BlobStore {
    /// The [`Blobs`] handle of module `module`.
    #[must_use]
    pub fn for_module(&self, module: &'static str, authz: Arc<dyn Authz>) -> ModuleBlobs {
        ModuleBlobs {
            store: self.clone(),
            module,
            authz,
        }
    }
}

impl ModuleBlobs {
    /// The module this handle is bound to.
    #[must_use]
    pub const fn module(&self) -> &'static str {
        self.module
    }

    /// The quotas for accounts and households without their own.
    pub(crate) fn quotas(&self) -> DefaultQuotas {
        self.store.settings().quotas
    }

    /// The engine `Grant::Via` is checked with.
    pub(crate) fn authz(&self) -> &dyn Authz {
        self.authz.as_ref()
    }

    /// Refuses an owner of another module: a module touches only its own objects' blobs.
    fn own(&self, owner: &GlobalId) -> Result<(), BlobError> {
        if owner.module() == self.module {
            Ok(())
        } else {
            Err(BlobError::ForeignOwner)
        }
    }

    async fn put_inner(
        &self,
        scope: &TxScope,
        body: ByteStream,
        expect: Option<BlobHash>,
        media_type: Option<&str>,
    ) -> Result<(BlobMeta, PutReceipt), BlobError> {
        let household = scope.household();
        let account = account_of(scope);
        let settings = self.store.settings();
        let store = self.store.clone();
        let (writer, _lease, mut reservation) =
            tokio::task::spawn_blocking(move || begin_put(&store, household, account))
                .await
                .map_err(|e| BlobError::Backend(e.to_string()))?
                .map_err(|e| stage(StageError::Disk(e)))?;
        let staged = stage_writer(writer, body, settings.max_size, expect, &mut reservation).await;
        let meta = match staged {
            Ok(staged) => reservation.commit(&staged, media_type).await?,
            Err(e) => {
                reservation.abort().await;
                return Err(e);
            }
        };
        let receipt = PutReceipt::mint(meta.hash, household, self.module);
        Ok((meta, receipt))
    }
}

/// The step free disk space is rounded down to for a caller who does not manage the
/// household.
const COARSE: u64 = 1 << 30;

/// The account whose quota `scope` writes against; a job has none.
fn account_of(scope: &TxScope) -> Option<AccountId> {
    match scope.actor() {
        Actor::Principal(p) => p.account_id(),
        _ => None,
    }
}

/// Module puts have no upload row. Keep the locked descriptor alive through
/// publication, even after the writer has finished and closed its copy.
fn begin_put(
    store: &BlobStore,
    household: HouseholdId,
    account: Option<AccountId>,
) -> std::io::Result<(StagedWriter, std::fs::File, Reservation)> {
    use std::os::unix::fs::MetadataExt as _;

    let dir = store.backend().staging_dir();
    std::fs::create_dir_all(dir.join(household.uuid().to_string()))?;
    loop {
        let path = staging_path(dir, household, Uuid::now_v7());
        let file = std::fs::File::create_new(&path)?;
        // Arm cleanup here so cancellation during creation also removes the file.
        let reservation = Reservation::new(store.clone(), household, account, path.clone());
        file.lock()?;
        // A zero-grace sweep can win between creation and locking. Start with a
        // fresh name before polling the stream if the file was already unlinked.
        if file.metadata()?.nlink() != 0 {
            let writer = StagedWriter::new(path, tokio::fs::File::from_std(file.try_clone()?));
            return Ok((writer, file, reservation));
        }
    }
}

/// Stages `body` at `path`, reserving quota as the bytes arrive, and checks it against
/// `expect`.
pub(crate) async fn stage_body(
    path: &std::path::Path,
    body: ByteStream,
    max: u64,
    expect: Option<BlobHash>,
    reservation: &mut Reservation,
) -> Result<Staged, BlobError> {
    let writer = StagedWriter::create(path.to_owned()).await.map_err(stage)?;
    stage_writer(writer, body, max, expect, reservation).await
}

async fn stage_writer(
    mut writer: StagedWriter,
    mut body: ByteStream,
    max: u64,
    expect: Option<BlobHash>,
    reservation: &mut Reservation,
) -> Result<Staged, BlobError> {
    while let Some(chunk) = body.next().await {
        let chunk = chunk.map_err(|e| stage(StageError::Body(e)))?;
        let total = writer.len().saturating_add(chunk.len() as u64);
        if total > max {
            return Err(BlobError::TooLarge { max });
        }
        reservation.grow_to(total).await?;
        writer.write(&chunk).await.map_err(stage)?;
    }
    let staged = writer.finish().await.map_err(stage)?;
    match expect {
        Some(e) if e != staged.digests.blake3 => Err(BlobError::DigestMismatch),
        _ => Ok(staged),
    }
}

fn stage(error: StageError) -> BlobError {
    match error {
        StageError::TooLarge { max } => BlobError::TooLarge { max },
        StageError::Disk(e) => crate::space::failed("staging file", &e),
        e @ StageError::Body(_) => BlobError::Backend(e.to_string()),
    }
}

impl Blobs for ModuleBlobs {
    fn upload_expiry(&self) -> std::time::Duration {
        self.store.settings().upload_expiry
    }

    fn space<'a>(
        &'a self,
        scope: &'a TxScope,
    ) -> BoxFuture<'a, Result<Option<StorageSpace>, BlobError>> {
        Box::pin(async move {
            let household = scope.household();
            let mut tx = self.store.begin(scope).await?;
            let quotas = self.store.settings().quotas;
            let Actor::Principal(principal) = scope.actor() else {
                let (used, left) =
                    crate::usage::space(tx.conn(), household, None, quotas, true).await?;
                tx.commit().await.map_err(crate::store::problem)?;
                let disk = self.store.backend().background_available();
                let available = left.map_or(disk, |left| {
                    let kept = crate::space::for_uploads(used.saturating_add(left));
                    left.saturating_sub(kept).min(disk)
                });
                return Ok(Some(StorageSpace::new(used, available)));
            };
            let manages = self
                .authz
                .check(
                    &mut tx,
                    principal,
                    "manage",
                    &ObjectRef::new("core/household", household.uuid()),
                )
                .await
                .map_err(|e| BlobError::Backend(format!("authorization: {e}")))?;
            let (used, left) = crate::usage::space(
                tx.conn(),
                household,
                principal.account_id(),
                quotas,
                manages,
            )
            .await?;
            tx.commit().await.map_err(crate::store::problem)?;
            let mut disk = self.store.backend().staging_available();
            // Exact free space moves with every new byte anyone stores, which would
            // tell content the household holds from content it does not.
            if !manages {
                disk -= disk % COARSE;
            }
            let available = left.map_or(disk, |left| left.min(disk));
            Ok(Some(StorageSpace::new(used, available)))
        })
    }

    fn put<'a>(
        &'a self,
        scope: &'a TxScope,
        body: ByteStream,
        expect: Option<BlobHash>,
        media_type: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(BlobMeta, PutReceipt), BlobError>> {
        Box::pin(self.put_inner(scope, body, expect, media_type))
    }

    fn put_all<'a>(
        &'a self,
        scope: &'a TxScope,
        contents: Vec<bytes::Bytes>,
        media_type: Option<&'a str>,
    ) -> BoxFuture<'a, Result<Vec<(BlobMeta, PutReceipt)>, BlobError>> {
        Box::pin(async move {
            stube_sdk::blobs::check_batch(&contents)?;
            let household = scope.household();
            let metas = self
                .store
                .put_batch(household, account_of(scope), contents, media_type)
                .await?;
            Ok(metas
                .into_iter()
                .map(|meta| {
                    let receipt = PutReceipt::mint(meta.hash, household, self.module);
                    (meta, receipt)
                })
                .collect())
        })
    }

    fn read<'a>(
        &'a self,
        scope: &'a TxScope,
        owner: &'a GlobalId,
        hash: &'a BlobHash,
        range: ByteRange,
    ) -> BoxFuture<'a, Result<BlobRead, BlobError>> {
        Box::pin(async move {
            self.own(owner)?;
            let mut tx = self.store.begin(scope).await?;
            if !self.store.referenced(&mut tx, hash, owner).await? {
                return Err(BlobError::NotFound);
            }
            tx.commit().await.map_err(crate::store::problem)?;
            self.store.read(scope, hash, range).await
        })
    }

    fn lock<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        hashes: &'a [BlobHash],
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        Box::pin(refs::lock(tx, hashes))
    }

    fn reference<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        hash: &'a BlobHash,
        owner: &'a GlobalId,
        grant: Grant<'a>,
        hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        Box::pin(async move {
            self.own(owner)?;
            refs::reference(self, tx, p, hash, owner, grant, hint).await
        })
    }

    fn reference_scoped<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        scope: &'a TxScope,
        hash: &'a BlobHash,
        owner: &'a GlobalId,
        receipt: &'a PutReceipt,
        hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        Box::pin(async move {
            self.own(owner)?;
            refs::reference_scoped(self, tx, scope, hash, owner, receipt, hint).await
        })
    }

    fn reference_from_scoped<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        scope: &'a TxScope,
        hash: &'a BlobHash,
        source: &'a GlobalId,
        owner: &'a GlobalId,
        hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        Box::pin(async move {
            self.own(source)?;
            self.own(owner)?;
            refs::reference_from_scoped(self, tx, scope, hash, source, owner, hint).await
        })
    }

    fn retain<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        hash: &'a BlobHash,
        source: &'a GlobalId,
        owner: &'a GlobalId,
        account: AccountId,
    ) -> BoxFuture<'a, Result<BlobMeta, BlobError>> {
        Box::pin(async move {
            self.own(source)?;
            self.own(owner)?;
            refs::retain(self, tx, p, hash, source, owner, account).await
        })
    }

    fn keep<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        p: &'a Principal,
        hash: &'a BlobHash,
        source: &'a GlobalId,
        owner: &'a GlobalId,
    ) -> BoxFuture<'a, Result<BlobMeta, BlobError>> {
        Box::pin(async move {
            self.own(source)?;
            self.own(owner)?;
            refs::keep(self, tx, p, hash, source, owner).await
        })
    }

    fn release<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        owner: &'a GlobalId,
        hash: Option<&'a BlobHash>,
    ) -> BoxFuture<'a, Result<u64, BlobError>> {
        Box::pin(async move {
            self.own(owner)?;
            refs::release(tx, owner, hash).await
        })
    }
}
