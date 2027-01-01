//! The hook through which photo intelligence learns of photos (design D13). Photos works the
//! same without an implementation; it then looks for nothing in a photo.

use std::sync::{Arc, OnceLock};

use bytes::{Bytes, BytesMut};
use futures_util::TryStreamExt as _;
use stube_sdk::blobs::{BlobError, BlobHash, ByteRange};
use stube_sdk::db::sqlx;
use stube_sdk::mcp::ToolCallCtx;
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, GlobalId, ModuleCtx, ModuleError, Principal, Problem,
};
use uuid::Uuid;

use crate::PhotosConfig;
use crate::copies::{Listed, listed_beyond};
use crate::library::{library_ids, viewable_ids};
use crate::status::PhotosIntelligence;
use crate::timeline::AssetKind;

/// The largest preview handed out; the worker takes no larger picture.
const MAX_PREVIEW: usize = 32 * 1024 * 1024;

stube_sdk::id_kind!(Person, "photos", "person");

/// An asset whose preview is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetRef {
    /// The asset's module-local ID.
    pub id: Uuid,
    /// The revision that has this preview.
    pub revision: i64,
    /// Photo or video; a video's preview is its poster.
    pub kind: AssetKind,
    /// The file lies in a mounted folder, where thousands can come at once.
    pub mounted: bool,
}

/// What a household lets photo intelligence do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wants {
    /// The household setting `semantic_search`: photos may be read for finding them by what
    /// they show.
    pub embedding: bool,
    /// The household setting `face_recognition`.
    pub faces: bool,
}

/// The photos in which somebody sees a person.
#[derive(Debug)]
pub struct PersonPhotos {
    /// The ids of all photos they may view, of whoever.
    pub(crate) visible: Vec<Uuid>,
    /// Those of the person: one of identical copies and none that are hidden.
    pub(crate) listed: Listed,
}

/// What Photos tells an implementation. Each call shares the transaction of the change it
/// reports, so an error undoes that change and it is tried again.
pub trait PhotoIntelligence: std::fmt::Debug + Send + Sync {
    /// Takes the checked configuration of Photos, before [`Self::contribute`].
    ///
    /// # Errors
    ///
    /// A configuration the implementation cannot use; the server does not start.
    fn configure(&self, _config: &PhotosConfig) -> Result<(), ModuleError> {
        Ok(())
    }

    /// Adds the implementation's jobs, routes and types to those of Photos. A tool also needs
    /// a way for `Photos::call_tool` to reach it, which this trait does not have yet.
    ///
    /// # Errors
    ///
    /// A contribution that cannot be built; the server does not start.
    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError>;

    /// A preview of `asset` was stored, for a new photo or for changed content. Called also
    /// for a household that wants nothing.
    fn preview_ready<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        asset: AssetRef,
        wants: Wants,
    ) -> BoxFuture<'a, Result<(), Problem>>;

    /// `asset` is being deleted for good; everything derived from it must go too.
    fn asset_deleted<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        asset: Uuid,
    ) -> BoxFuture<'a, Result<(), Problem>>;

    /// Serves the tool `action`, or gives `None` when it is none that `contribute` added.
    fn call_tool<'a>(
        &'a self,
        _tool: &'a dyn ToolCallCtx,
        _action: &'a str,
        _args: serde_json::Value,
    ) -> BoxFuture<'a, Option<Result<serde_json::Value, Problem>>> {
        Box::pin(async { None })
    }

    /// Whom a call of the tool `action` changes, for the question before it runs; see
    /// [`stube_sdk::Module::call_target`].
    fn call_target<'a>(
        &'a self,
        _tool: &'a dyn ToolCallCtx,
        _action: &'a str,
        _args: &'a serde_json::Value,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(async { None })
    }

    /// The people whose faces are in `asset`, asked before it is deleted.
    fn people_in<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _asset: Uuid,
    ) -> BoxFuture<'a, Result<Vec<Uuid>, Problem>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// `people` lost faces with a deleted photo; who has no name and no face any more goes too.
    /// The last step that locks anything: people are locked after photos and faces.
    fn people_left<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _people: &'a [Uuid],
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async { Ok(()) })
    }

    /// The photos of `person` that `principal` sees: at least one.
    ///
    /// # Errors
    ///
    /// `not-found` when they may not see the person, there is none, or `wants` no faces.
    fn person_assets<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _principal: &'a Principal,
        _person: Uuid,
        _wants: Wants,
    ) -> BoxFuture<'a, Result<PersonPhotos, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }

    /// How the reading of the household in `scope` goes, for a person who `manages` it or not.
    /// Only the first may learn how the worker is.
    fn status<'a>(
        &'a self,
        scope: &'a TxScope,
        manages: bool,
    ) -> BoxFuture<'a, Result<PhotosIntelligence, Problem>>;
}

/// The hook as Photos hands it to its own jobs and event handlers.
pub(crate) type Hook = Option<Arc<dyn PhotoIntelligence>>;

/// `hook` with what the household in `scope` wants now. Without an implementation no setting
/// is read, so that Photos does not depend on one it has no use for.
pub(crate) async fn with_wants<'a>(
    ctx: &ModuleCtx,
    scope: &TxScope,
    hook: Option<&'a dyn PhotoIntelligence>,
) -> Result<Option<(&'a dyn PhotoIntelligence, Wants)>, Problem> {
    match hook {
        Some(hook) => Ok(Some((hook, crate::settings::wants(ctx, scope).await?))),
        None => Ok(None),
    }
}

/// The only way an implementation reaches the data of Photos.
#[derive(Debug, Clone)]
pub struct PhotosStore(Arc<OnceLock<ModuleCtx>>);

impl PhotosStore {
    pub(crate) const fn new(context: Arc<OnceLock<ModuleCtx>>) -> Self {
        Self(context)
    }

    pub(crate) fn ctx(&self) -> Result<&ModuleCtx, Problem> {
        self.0
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::Internal))
    }

    /// What the household in `scope` wants now.
    ///
    /// # Errors
    ///
    /// The settings service's failure.
    pub async fn settings(&self, scope: &TxScope) -> Result<Wants, Problem> {
        crate::settings::wants(self.ctx()?, scope).await
    }

    /// The ids of all photos `principal` may view, and which of them stands for each, their own
    /// before one that others share, and which they have hidden.
    ///
    /// # Errors
    ///
    /// `library-too-large`, or a failure of authorization or the database.
    pub(crate) async fn seen(
        &self,
        tx: &mut HouseholdTx,
        principal: &Principal,
    ) -> Result<(Vec<Uuid>, Arc<Listed>), Problem> {
        let ctx = self.ctx()?;
        let max = crate::http::config(ctx)?.max_library_set;
        let authz = ctx.authz()?;
        let ids = viewable_ids(tx, authz, principal, max).await?;
        let library = library_ids(tx, authz, principal, max).await?;
        let listed = listed_beyond(tx, authz, principal, &ids, &library).await?;
        Ok((ids, listed))
    }

    /// The upright JPEG preview of `asset`. This checks no person's access: for a request,
    /// check `view` on the asset first.
    ///
    /// # Errors
    ///
    /// `not-found` when the household in `scope` has no such asset, or it is in the trash or
    /// has no preview; `internal` when storage fails.
    pub async fn preview(&self, scope: &TxScope, asset: Uuid) -> Result<Bytes, Problem> {
        let internal = || Problem::core(CoreProblem::Internal);
        let not_found = || Problem::core(CoreProblem::NotFound);
        let ctx = self.ctx()?;
        let mut tx = ctx.begin(scope).await.map_err(|_| internal())?;
        let hash: Option<String> = sqlx::query_scalar(
            "SELECT d.blob_hash FROM m_photos.derivatives d JOIN m_photos.assets a \
               ON a.household_id = d.household_id AND a.id = d.asset_id \
             WHERE d.household_id = $1 AND d.asset_id = $2 AND d.variant = 'preview' \
               AND d.format = 'jpeg' AND a.state = 'ready' AND a.trashed_at IS NULL",
        )
        .bind(tx.household())
        .bind(asset)
        .fetch_optional(tx.conn())
        .await
        .map_err(|_| internal())?;
        tx.commit().await.map_err(|_| internal())?;
        self.preview_at(scope, asset, &hash.ok_or_else(not_found)?)
            .await
    }

    /// The preview of `asset` that is stored under `hash`, or `not-found` when it is gone.
    /// Like [`Self::preview`], this checks no person's access.
    pub(crate) async fn preview_at(
        &self,
        scope: &TxScope,
        asset: Uuid,
        hash: &str,
    ) -> Result<Bytes, Problem> {
        let internal = || Problem::core(CoreProblem::Internal);
        let ctx = self.ctx()?;
        let hash: BlobHash = hash.parse().map_err(|_| internal())?;
        let owner =
            GlobalId::from_parts(crate::MODULE_ID, "asset", asset).map_err(|_| internal())?;
        let mut body = match ctx
            .blobs()
            .map_err(|_| internal())?
            .read(scope, &owner, &hash, ByteRange::Full)
            .await
        {
            Ok(blob) => blob.body,
            Err(BlobError::NotFound) => return Err(Problem::core(CoreProblem::NotFound)),
            Err(_) => return Err(internal()),
        };
        let mut preview = BytesMut::new();
        while let Some(chunk) = body.try_next().await.map_err(|_| internal())? {
            if preview.len() + chunk.len() > MAX_PREVIEW {
                return Err(internal());
            }
            preview.extend_from_slice(&chunk);
        }
        Ok(preview.freeze())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use bytes::Bytes;
    use futures_util::FutureExt as _;
    use serde_json::json;
    use stube_db::testing::TestDb;
    use stube_sdk::HouseholdId;
    use stube_sdk::blobs::{Blobs, ByteStream};
    use stube_sdk::jobs::JobKind;

    use super::*;
    use crate::derive::{DeriveFailure, publish_ready};
    use crate::extract::tests::{
        JobControl, MemoryBlobs, derive_handler_with, insert_asset, intelligence_context,
    };
    use crate::test_support::{begin, household, migrated};

    #[derive(Debug, PartialEq, Eq)]
    enum Call {
        Ready(AssetRef, Wants),
        Deleted(Uuid),
        Left(Vec<Uuid>),
    }

    /// An implementation that notes what it is told, or fails.
    #[derive(Debug, Default)]
    struct Fake {
        calls: Mutex<Vec<Call>>,
        fails: bool,
    }

    impl Fake {
        fn note(&self, call: Call) -> BoxFuture<'_, Result<(), Problem>> {
            self.calls.lock().unwrap().push(call);
            let fails = self.fails;
            async move {
                if fails {
                    Err(Problem::core(CoreProblem::Internal))
                } else {
                    Ok(())
                }
            }
            .boxed()
        }
    }

    impl PhotoIntelligence for Fake {
        fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
            #[derive(Debug)]
            struct Idle;
            impl stube_sdk::jobs::JobHandler for Idle {
                fn run(
                    &self,
                    _: stube_sdk::jobs::JobCtx,
                    _: String,
                ) -> BoxFuture<'static, stube_sdk::jobs::JobOutcome> {
                    async { stube_sdk::jobs::JobOutcome::Done }.boxed()
                }
            }
            contributions.add(JobKind::new("photos.fake", Arc::new(Idle)));
            Ok(())
        }

        fn preview_ready<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            asset: AssetRef,
            wants: Wants,
        ) -> BoxFuture<'a, Result<(), Problem>> {
            self.note(Call::Ready(asset, wants))
        }

        fn asset_deleted<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            asset: Uuid,
        ) -> BoxFuture<'a, Result<(), Problem>> {
            self.note(Call::Deleted(asset))
        }

        fn people_in<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            asset: Uuid,
        ) -> BoxFuture<'a, Result<Vec<Uuid>, Problem>> {
            async move { Ok(vec![asset]) }.boxed()
        }

        fn people_left<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            people: &'a [Uuid],
        ) -> BoxFuture<'a, Result<(), Problem>> {
            self.note(Call::Left(people.to_vec()))
        }

        fn status<'a>(
            &'a self,
            _: &'a TxScope,
            _: bool,
        ) -> BoxFuture<'a, Result<PhotosIntelligence, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::Internal)) })
        }
    }

    const PHOTO: &[u8] = include_bytes!("../testdata/derive-worker.jpg");

    struct World {
        test_db: TestDb,
        home: HouseholdId,
        blobs: Arc<MemoryBlobs>,
        ctx: ModuleCtx,
    }

    impl World {
        /// A household that stored `settings`, or a host without a settings service.
        async fn new(settings: Option<serde_json::Value>) -> Self {
            let test_db = migrated().await;
            let home = household(test_db.db(), "Photos").await;
            let blobs = Arc::new(MemoryBlobs::default());
            let service: Arc<dyn Blobs> = blobs.clone();
            let ctx = intelligence_context(test_db.db(), PHOTO.to_vec(), service, settings);
            Self {
                test_db,
                home,
                blobs,
                ctx,
            }
        }

        fn scope(&self) -> TxScope {
            TxScope::for_job(self.home, "photos.test")
        }

        fn store(&self) -> PhotosStore {
            PhotosStore::new(Arc::new(OnceLock::from(self.ctx.clone())))
        }

        /// What the last transaction of `photos.derive` does with `hook`.
        async fn ready(&self, hook: Option<&Fake>) -> Result<AssetRef, DeriveFailure> {
            let asset = AssetRef {
                id: Uuid::now_v7(),
                revision: 2,
                kind: AssetKind::Photo,
                mounted: false,
            };
            let owner = GlobalId::from_parts("photos", "asset", asset.id).unwrap();
            let hook = hook.map(|fake| -> &dyn PhotoIntelligence { fake });
            let hook = with_wants(&self.ctx, &self.scope(), hook).await.unwrap();
            let mut tx = begin(self.test_db.db(), self.home).await;
            publish_ready(&self.ctx, &mut tx, owner, asset, hook).await?;
            Ok(asset)
        }

        /// A ready asset of the household whose stored preview is `preview`.
        async fn previewed(&self, preview: &'static [u8]) -> Uuid {
            let (asset, _) =
                insert_asset(self.test_db.db(), self.home, None, "image/jpeg", "a.jpg", 4).await;
            let body: ByteStream = Box::pin(futures_util::stream::once(async move {
                Ok(Bytes::from_static(preview))
            }));
            let (meta, _) = self
                .blobs
                .put(&self.scope(), body, None, Some("image/jpeg"))
                .await
                .unwrap();
            self.run(
                "UPDATE m_photos.assets SET state = 'ready' WHERE id = $1",
                asset,
            )
            .await;
            let mut tx = begin(self.test_db.db(), self.home).await;
            sqlx::query(
                "INSERT INTO m_photos.derivatives (household_id, asset_id, variant, format, \
                 blob_hash, width, height, bytes) VALUES ($1, $2, 'preview', 'jpeg', $3, 4, 4, 9)",
            )
            .bind(self.home)
            .bind(asset)
            .bind(meta.hash.to_string())
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            asset
        }

        async fn run(&self, statement: &'static str, asset: Uuid) {
            let mut tx = begin(self.test_db.db(), self.home).await;
            sqlx::query(statement)
                .bind(asset)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
    }

    #[tokio::test]
    async fn preview_ready_called_with_wants() {
        for (stored, embedding, faces) in [
            (json!({}), true, false),
            (json!({"face_recognition": true}), true, true),
            (json!({"semantic_search": false}), false, false),
        ] {
            let wants = Wants { embedding, faces };
            let world = World::new(Some(stored)).await;
            let fake = Fake::default();

            let asset = world.ready(Some(&fake)).await.unwrap();

            assert_eq!(*fake.calls.lock().unwrap(), [Call::Ready(asset, wants)]);
            let settings = world.store().settings(&world.scope()).await;
            assert_eq!(settings.unwrap(), wants);
        }
    }

    /// The whole job, with the real decoders; `extract::tests` says how to run it.
    #[tokio::test]
    #[ignore = "requires the disposable Linux media toolchain; run with --include-ignored"]
    async fn derive_worker_tells_the_hook_and_stores_a_preview_it_can_read() {
        let world = World::new(Some(json!({"face_recognition": true}))).await;
        let fake = Arc::new(Fake::default());
        let hook: Arc<dyn PhotoIntelligence> = fake.clone();
        let db = world.test_db.db();
        let etag = Some("etag-v1");
        let (asset, _) =
            insert_asset(db, world.home, etag, "image/jpeg", "a.jpg", PHOTO.len()).await;
        world
            .run(
                "UPDATE m_photos.assets SET width = 32, height = 24 WHERE id = $1",
                asset,
            )
            .await;
        let job = stube_sdk::jobs::JobCtx::new(
            stube_sdk::jobs::JobId::new(),
            "photos.derive",
            Some(world.home),
            1,
            Arc::new(JobControl),
        );
        let payload = json!({"asset": asset, "content_version": 1}).to_string();

        let outcome = derive_handler_with(world.ctx.clone(), Some(hook))
            .run(job, payload)
            .await;

        assert_eq!(outcome, stube_sdk::jobs::JobOutcome::Done);
        let ready = AssetRef {
            id: asset,
            revision: 2,
            kind: AssetKind::Photo,
            mounted: false,
        };
        assert_eq!(
            *fake.calls.lock().unwrap(),
            [Call::Ready(
                ready,
                Wants {
                    embedding: true,
                    faces: true
                }
            )]
        );
        let preview = world.store().preview(&world.scope(), asset).await.unwrap();
        let format = image::guess_format(&preview).unwrap();
        assert_eq!(format, image::ImageFormat::Jpeg);
    }

    #[tokio::test]
    async fn not_called_without_impl() {
        let world = World::new(None).await;

        world.ready(None).await.unwrap();

        let fake = Fake::default();
        let refused = with_wants(&world.ctx, &world.scope(), Some(&fake)).await;
        assert!(refused.is_err(), "without the setting nobody is told");
    }

    #[tokio::test]
    async fn a_failing_hook_retries_the_preview() {
        let world = World::new(Some(json!({}))).await;
        let fake = Fake {
            fails: true,
            ..Fake::default()
        };

        let failed = world.ready(Some(&fake)).await;

        assert!(matches!(
            failed,
            Err(DeriveFailure::Retry("intelligence-hook"))
        ));
    }

    #[tokio::test]
    async fn store_preview_returns_jpeg() {
        let world = World::new(None).await;
        let asset = world.previewed(b"a preview").await;

        let preview = world.store().preview(&world.scope(), asset).await.unwrap();

        assert_eq!(preview, Bytes::from_static(b"a preview"));
    }

    #[tokio::test]
    async fn store_preview_hides_other_households_and_the_trash() {
        let world = World::new(None).await;
        let asset = world.previewed(b"a preview").await;
        let other = household(world.test_db.db(), "Other").await;
        let store = world.store();

        let foreign = store
            .preview(&TxScope::for_job(other, "photos.test"), asset)
            .await
            .unwrap_err();
        world
            .run(
                "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
                asset,
            )
            .await;
        let trashed = store.preview(&world.scope(), asset).await.unwrap_err();

        assert_eq!(foreign.status(), http::StatusCode::NOT_FOUND);
        assert_eq!(trashed.status(), http::StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn deleting_an_asset_tells_the_hook() {
        let test_db = migrated().await;
        let home = household(test_db.db(), "Photos").await;
        let fake = Arc::new(Fake::default());

        let hook: Arc<dyn PhotoIntelligence> = fake.clone();
        let asset = crate::lifecycle::tests::delete_with_hook(test_db.db(), home, Some(hook)).await;

        assert_eq!(
            *fake.calls.lock().unwrap(),
            [Call::Deleted(asset), Call::Left(vec![asset])]
        );
    }

    #[test]
    fn an_implementation_contributes_with_photos() {
        let mut registry = stube_sdk::Registry::default();
        for capability in crate::manifest::manifest().capabilities {
            registry.provide(*capability);
        }
        let photos = crate::Photos::with_intelligence(|_| Arc::new(Fake::default()));
        registry.register(Box::new(photos)).unwrap();
        let order = registry
            .resolve(&stube_sdk::ModulesConfig::default())
            .unwrap();
        let validators = crate::test_support::unchecked_validators();

        let collected = stube_sdk::contributions::collect(&order, &validators).unwrap();

        assert!(
            collected
                .contributions
                .get::<JobKind>()
                .any(|(module, kind)| module == "photos" && kind.kind == "photos.fake")
        );
    }
}
