//! The hook through which photo intelligence learns of photos (design D13). Photos works the
//! same without an implementation; it then looks for nothing in a photo.

use std::sync::{Arc, OnceLock};

use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{BoxFuture, Contributions, CoreProblem, ModuleCtx, ModuleError, Problem};
use uuid::Uuid;

use crate::timeline::AssetKind;

/// An asset whose preview is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AssetRef {
    /// The asset's module-local ID.
    pub id: Uuid,
    /// The revision that has this preview.
    pub revision: i64,
    /// Photo or video; a video's preview is its poster.
    pub kind: AssetKind,
}

/// What a household lets photo intelligence do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wants {
    /// The household setting `face_recognition`.
    pub faces: bool,
}

/// What Photos tells an implementation. Each call shares the transaction of the change it
/// reports, so an error undoes that change and it is tried again.
pub trait PhotoIntelligence: std::fmt::Debug + Send + Sync {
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

    fn ctx(&self) -> Result<&ModuleCtx, Problem> {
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
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use futures_util::FutureExt as _;
    use serde_json::json;
    use stube_db::testing::TestDb;
    use stube_sdk::GlobalId;
    use stube_sdk::HouseholdId;
    use stube_sdk::jobs::JobKind;

    use super::*;
    use crate::derive::{DeriveFailure, publish_ready};
    use crate::extract::tests::{MemoryBlobs, intelligence_context};
    use crate::test_support::{begin, household, migrated};

    #[derive(Debug, PartialEq, Eq)]
    enum Call {
        Ready(AssetRef, Wants),
        Deleted(Uuid),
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
    }

    struct World {
        test_db: TestDb,
        home: HouseholdId,
        ctx: ModuleCtx,
    }

    impl World {
        /// A household that stored `settings`, or a host without a settings service.
        async fn new(settings: Option<serde_json::Value>) -> Self {
            let test_db = migrated().await;
            let home = household(test_db.db(), "Photos").await;
            let ctx = intelligence_context(
                test_db.db(),
                Vec::new(),
                Arc::new(MemoryBlobs::default()),
                settings,
            );
            Self { test_db, home, ctx }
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
            };
            let owner = GlobalId::from_parts("photos", "asset", asset.id).unwrap();
            let hook = hook.map(|fake| -> &dyn PhotoIntelligence { fake });
            let hook = with_wants(&self.ctx, &self.scope(), hook).await.unwrap();
            let mut tx = begin(self.test_db.db(), self.home).await;
            publish_ready(&self.ctx, &mut tx, owner, asset, hook).await?;
            Ok(asset)
        }
    }

    #[tokio::test]
    async fn preview_ready_called_with_wants() {
        for (stored, faces) in [
            (json!({}), false),
            (json!({"face_recognition": true}), true),
        ] {
            let world = World::new(Some(stored)).await;
            let fake = Fake::default();

            let asset = world.ready(Some(&fake)).await.unwrap();

            assert_eq!(
                *fake.calls.lock().unwrap(),
                [Call::Ready(asset, Wants { faces })]
            );
            let settings = world.store().settings(&world.scope()).await;
            assert_eq!(settings.unwrap(), Wants { faces });
        }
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
    async fn deleting_an_asset_tells_the_hook() {
        let test_db = migrated().await;
        let home = household(test_db.db(), "Photos").await;
        let fake = Arc::new(Fake::default());

        let hook: Arc<dyn PhotoIntelligence> = fake.clone();
        let asset = crate::lifecycle::tests::delete_with_hook(test_db.db(), home, Some(hook)).await;

        assert_eq!(*fake.calls.lock().unwrap(), [Call::Deleted(asset)]);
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
