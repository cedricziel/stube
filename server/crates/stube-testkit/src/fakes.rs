//! The contexts that host a module's routes in tests: a [`ModuleCtx`] whose sealer,
//! household choices and cursors do nothing, and whose module is on everywhere.

use std::collections::BTreeSet;
use std::sync::Arc;

use std::collections::BTreeMap;
use stube_sdk::authz::Authz;
use stube_sdk::ctx::{ModuleCtx, ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::records::{Collection, Deleted, Records, Row, Value};
use stube_sdk::scratch::{Scratch, ScratchError, ScratchFile, ScratchUsage};
use stube_sdk::sealer::{DerivedKey, KeyOps, SealError, Sealer};
use stube_sdk::search::{IndexDocument, Search, SearchError, SearchPage, SearchQuery};
use stube_sdk::{
    BoxFuture, CoreProblem, Cursors, GlobalId, HouseholdId, HouseholdTx, Manifest, Principal,
    Problem,
};

/// A search service that keeps nothing and finds nothing.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoSearch;

impl Search for NoSearch {
    fn index<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: IndexDocument,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(async { Ok(()) })
    }

    fn remove<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a GlobalId,
        _: i64,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(async { Ok(()) })
    }

    fn remove_audience<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a GlobalId,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(async { Ok(()) })
    }

    fn query<'a>(
        &'a self,
        _: &'a Principal,
        _: SearchQuery,
    ) -> BoxFuture<'a, Result<SearchPage, Problem>> {
        Box::pin(async { Ok(SearchPage::new(Vec::new(), None, Vec::new(), true)) })
    }
}

/// A sealer that cannot seal: tests that do not exercise sealing get a loud failure.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoSealer;

impl Sealer for NoSealer {
    fn seal(&self, _: &str, _: &[u8], _: &[u8]) -> Result<Vec<u8>, SealError> {
        Err(SealError::Failed)
    }

    fn open(&self, _: &str, _: &[u8], _: &[u8]) -> Result<Vec<u8>, SealError> {
        Err(SealError::Invalid)
    }

    fn derive(&self, _: &str, _: &[u8]) -> DerivedKey {
        DerivedKey::new(Arc::new(NoSealer))
    }
}

impl KeyOps for NoSealer {
    fn seal(&self, _: &[u8], _: &[u8]) -> Result<Vec<u8>, SealError> {
        Err(SealError::Failed)
    }

    fn open(&self, _: &[u8], _: &[u8]) -> Result<Vec<u8>, SealError> {
        Err(SealError::Invalid)
    }

    fn mac(&self, _: &[u8]) -> Vec<u8> {
        Vec::new()
    }

    fn verify_mac(&self, _: &[u8], _: &[u8]) -> bool {
        false
    }
}

/// A module registry with every module on.
#[derive(Debug, Default, Clone, Copy)]
pub struct AllModulesOn;

impl HouseholdModules for AllModulesOn {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        _: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        Box::pin(async { Ok(true) })
    }

    fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        Box::pin(async { Ok(BTreeSet::new()) })
    }
}

/// Cursors that do not seal: every list is a single page.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoCursors;

impl Cursors for NoCursors {
    fn seal(
        &self,
        _: &Principal,
        _: &str,
        _: [u8; 32],
        _: &serde_json::Value,
    ) -> Result<String, Problem> {
        Err(Problem::core(CoreProblem::Internal))
    }

    fn open(
        &self,
        _: &Principal,
        _: &str,
        _: [u8; 32],
        _: &str,
    ) -> Result<serde_json::Value, Problem> {
        Err(Problem::core(CoreProblem::Validation))
    }
}

/// A context for a module whose manifest declares no service-backed capability.
///
/// # Errors
///
/// The built-in authorization types or the context could not be built, or a declared
/// capability needs a service the helper does not provide.
pub fn context(manifest: &Manifest) -> Result<ModuleCtx, String> {
    let schema = stube_authz::schema::compile(
        stube_authz::builtins::builtins()
            .iter()
            .map(|def| ("core", def)),
    )
    .map_err(|errors| {
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    })?;
    ModuleCtxBuilder::new(
        manifest,
        serde_json::Value::Null,
        ModuleMetrics::new(manifest.id, Arc::new(SharedMetrics::default())),
    )
    // The catalog's own service; `mcp` names no trait the context hands out.
    .service::<()>(stube_sdk::Capability::Mcp, Arc::new(()))
    // Record comparisons are host-owned; `record-comparisons` names no ctx accessor.
    .service::<()>(stube_sdk::Capability::RecordComparisons, Arc::new(()))
    // Actions are dispatched through contributions; `actions` names no ctx accessor.
    .service::<()>(stube_sdk::Capability::Actions, Arc::new(()))
    .service::<dyn Authz>(
        stube_sdk::Capability::Authz,
        Arc::new(stube_authz::engine::Engine::new(Arc::new(schema))),
    )
    .service::<dyn Records>(stube_sdk::Capability::Records, Arc::new(NoRecords))
    .sealer(Arc::new(NoSealer))
    .household_modules(Arc::new(AllModulesOn))
    .cursors(Arc::new(NoCursors))
    .build()
    .map_err(|error| error.to_string())
}

/// A scratch directory in a temporary folder that goes with the value, for modules that
/// declare the `scratch` capability. It reports an empty folder with a quota of 1 GiB.
#[derive(Debug)]
pub struct TempScratch {
    dir: tempfile::TempDir,
    quota: u64,
}

impl TempScratch {
    /// A scratch directory with a quota of 1 GiB.
    ///
    /// # Panics
    ///
    /// The temporary directory cannot be made.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "a test fake that cannot make its folder is unusable"
    )]
    pub fn new() -> Self {
        Self {
            dir: tempfile::tempdir().expect("a temporary scratch directory"),
            quota: 1 << 30,
        }
    }
}

impl Default for TempScratch {
    fn default() -> Self {
        Self::new()
    }
}

impl Scratch for TempScratch {
    fn dir(&self) -> &std::path::Path {
        self.dir.path()
    }

    fn create<'a>(&'a self, rel: &'a str) -> BoxFuture<'a, Result<ScratchFile, ScratchError>> {
        Box::pin(async move {
            stube_sdk::scratch::validate_rel_path(rel)?;
            let path = self.dir.path().join(rel);
            if let Some(parent) = path.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            let file = tokio::fs::File::create(path).await?;
            Ok(ScratchFile::new(
                file,
                Arc::new(std::sync::atomic::AtomicU64::new(0)),
                self.quota,
            ))
        })
    }

    fn remove<'a>(&'a self, rel: &'a str) -> BoxFuture<'a, Result<(), ScratchError>> {
        Box::pin(async move {
            stube_sdk::scratch::validate_rel_path(rel)?;
            let path = self.dir.path().join(rel);
            let removed = match tokio::fs::metadata(&path).await {
                Ok(meta) if meta.is_dir() => tokio::fs::remove_dir_all(&path).await,
                Ok(_) => tokio::fs::remove_file(&path).await,
                Err(error) => Err(error),
            };
            match removed {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    Err(ScratchError::Io(error))
                }
                _ => Ok(()),
            }
        })
    }

    fn usage(&self) -> ScratchUsage {
        ScratchUsage::new(0, self.quota)
    }
}

/// A Records provider for manifest tests. It has no data and permits no writes.
#[derive(Debug)]
pub struct NoRecords;

impl Records for NoRecords {
    fn export<'a>(
        &'a self,
        _: &'a Principal,
        _: uuid::Uuid,
    ) -> BoxFuture<'a, Result<Box<dyn stube_sdk::records::Snapshot>, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }
    fn query<'a>(
        &'a self,
        _: &'a Principal,
        _: uuid::Uuid,
        _: stube_sdk::records::Query,
    ) -> BoxFuture<'a, Result<stube_sdk::records::Page, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }
    fn insert<'a>(
        &'a self,
        _: &'a Principal,
        _: Option<&'a stube_sdk::IdempotencyCompletion>,
        _: uuid::Uuid,
        _: BTreeMap<uuid::Uuid, Value>,
    ) -> BoxFuture<'a, Result<Row, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }
    fn get<'a>(
        &'a self,
        _: &'a Principal,
        _: uuid::Uuid,
        _: uuid::Uuid,
    ) -> BoxFuture<'a, Result<Row, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }
    fn patch<'a>(
        &'a self,
        _: &'a Principal,
        _: Option<&'a stube_sdk::IdempotencyCompletion>,
        _: uuid::Uuid,
        _: uuid::Uuid,
        _: i64,
        _: BTreeMap<uuid::Uuid, Option<Value>>,
    ) -> BoxFuture<'a, Result<Row, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }
    fn delete<'a>(
        &'a self,
        _: &'a Principal,
        _: Option<&'a stube_sdk::IdempotencyCompletion>,
        _: uuid::Uuid,
        _: uuid::Uuid,
        _: i64,
    ) -> BoxFuture<'a, Result<Deleted, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }

    fn alter<'a>(
        &'a self,
        _: &'a Principal,
        _: Option<&'a stube_sdk::IdempotencyCompletion>,
        _: uuid::Uuid,
        _: i64,
        _: stube_sdk::records::SchemaChange,
    ) -> BoxFuture<'a, Result<Collection, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }
    fn grants<'a>(
        &'a self,
        _: &'a Principal,
        _: uuid::Uuid,
    ) -> BoxFuture<'a, Result<Vec<stube_sdk::records::Grant>, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }
    fn grant<'a>(
        &'a self,
        _: &'a Principal,
        _: Option<&'a stube_sdk::IdempotencyCompletion>,
        _: uuid::Uuid,
        _: i64,
        _: stube_sdk::AccountId,
        _: Option<stube_sdk::records::Role>,
    ) -> BoxFuture<'a, Result<Collection, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }

    fn create<'a>(
        &'a self,
        _: &'a Principal,
        _: Option<&'a stube_sdk::IdempotencyCompletion>,
        _: &'a str,
    ) -> BoxFuture<'a, Result<Collection, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Forbidden)) })
    }

    fn open<'a>(
        &'a self,
        _: &'a Principal,
        _: uuid::Uuid,
    ) -> BoxFuture<'a, Result<Collection, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }

    fn list<'a>(&'a self, _: &'a Principal) -> BoxFuture<'a, Result<Vec<Collection>, Problem>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}
