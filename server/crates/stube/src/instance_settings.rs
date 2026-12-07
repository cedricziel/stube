//! Module instance settings behind `ctx.instance_settings()` (files design D25): the
//! calling module's own document, cached for five seconds, written only by an
//! instance administrator.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;
use stube_db::Db;
use stube_db::instance_settings::InstanceSettingsStore;
use stube_sdk::{BoxFuture, CoreProblem, Principal, Problem};

/// How long a module's document is reused before it is read again, so a change made by
/// another process reaches every reader in five seconds.
const CACHE_TTL: Duration = Duration::from_secs(5);

type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

/// The instance settings of one module: [`stube_sdk::InstanceSettings`] bound to it.
pub struct ModuleInstanceSettings {
    module: &'static str,
    db: Db,
    store: Arc<InstanceSettingsStore>,
    /// The last document read and when, so a job reading settings on every run does not
    /// hit the database each time.
    cache: Mutex<Option<(Instant, Value)>>,
    now: Clock,
}

impl std::fmt::Debug for ModuleInstanceSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModuleInstanceSettings")
            .field("module", &self.module)
            .finish_non_exhaustive()
    }
}

impl ModuleInstanceSettings {
    /// The settings of `module`, stored through `store` in `db`.
    #[must_use]
    pub fn new(module: &'static str, db: Db, store: Arc<InstanceSettingsStore>) -> Self {
        Self {
            module,
            db,
            store,
            cache: Mutex::new(None),
            now: Arc::new(Instant::now),
        }
    }

    /// The same service with `now` as its clock.
    #[must_use]
    pub fn with_clock(mut self, now: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        self.now = Arc::new(now);
        self
    }

    fn cached(&self) -> Option<Value> {
        let now = (self.now)();
        let cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache
            .as_ref()
            .filter(|(read, _)| now.saturating_duration_since(*read) < CACHE_TTL)
            .map(|(_, value)| value.clone())
    }

    fn remember(&self, value: &Value) {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        *cache = Some(((self.now)(), value.clone()));
    }
}

impl stube_sdk::InstanceSettings for ModuleInstanceSettings {
    fn get(&self) -> BoxFuture<'_, Result<Value, Problem>> {
        Box::pin(async move {
            if let Some(value) = self.cached() {
                return Ok(value);
            }
            let value = self.store.effective(&self.db, self.module).await?;
            self.remember(&value);
            Ok(value)
        })
    }

    fn put<'a>(
        &'a self,
        principal: &'a Principal,
        value: &'a Value,
    ) -> BoxFuture<'a, Result<Value, Problem>> {
        Box::pin(async move {
            if !principal.is_instance_admin() {
                return Err(Problem::core(CoreProblem::Forbidden));
            }
            let updated_by = principal
                .account_id()
                .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
            let stored = self
                .store
                .put(&self.db, self.module, value, updated_by)
                .await?;
            self.remember(&stored);
            Ok(stored)
        })
    }
}
