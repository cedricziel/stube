//! Module instance settings behind `ctx.instance_settings()` (files design D25): the
//! calling module's own document, cached for five seconds, written only by an
//! instance administrator.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;
use stube_db::Db;
use stube_db::instance_settings::InstanceSettingsStore;
use stube_sdk::{
    AccountId, BoxFuture, CoreProblem, IfMatch, InstanceAuditEntry, InstanceDocument, Principal,
    Problem,
};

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

    /// Caches `value`, read or written as of `at`; an entry from a later moment is
    /// never replaced by an earlier one.
    fn remember(&self, at: Instant, value: &Value) {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if cache.as_ref().is_none_or(|(read, _)| *read <= at) {
            *cache = Some((at, value.clone()));
        }
    }
}

impl stube_sdk::InstanceSettings for ModuleInstanceSettings {
    fn get(&self) -> BoxFuture<'_, Result<Value, Problem>> {
        Box::pin(async move {
            if let Some(value) = self.cached() {
                return Ok(value);
            }
            // The cache is stamped when the read starts: a write committed after this
            // moment must not be hidden for five seconds past it.
            let started = (self.now)();
            let value = self.store.effective(&self.db, self.module).await?;
            self.remember(started, &value);
            Ok(value)
        })
    }

    fn put<'a>(
        &'a self,
        principal: &'a Principal,
        value: &'a Value,
    ) -> BoxFuture<'a, Result<Value, Problem>> {
        Box::pin(async move {
            let updated_by = admin(principal)?;
            let stored = self
                .store
                .put(&self.db, self.module, value, updated_by)
                .await?;
            // Stamped after the commit, when the write became visible.
            self.remember((self.now)(), &stored);
            Ok(stored)
        })
    }

    fn patch<'a>(
        &'a self,
        principal: &'a Principal,
        patch: &'a Value,
    ) -> BoxFuture<'a, Result<Value, Problem>> {
        Box::pin(async move {
            let updated_by = admin(principal)?;
            let stored = self
                .store
                .patch(&self.db, self.module, patch, updated_by)
                .await?;
            self.remember((self.now)(), &stored);
            Ok(stored)
        })
    }

    fn current(&self) -> BoxFuture<'_, Result<InstanceDocument, Problem>> {
        Box::pin(async move {
            let started = (self.now)();
            let value = self.store.effective(&self.db, self.module).await?;
            self.remember(started, &value);
            Ok(InstanceDocument::new(value))
        })
    }

    fn change<'a>(
        &'a self,
        principal: &'a Principal,
        patch: &'a Value,
        if_match: &'a IfMatch,
        entry: &'a InstanceAuditEntry,
    ) -> BoxFuture<'a, Result<InstanceDocument, Problem>> {
        Box::pin(async move {
            let updated_by = admin(principal)?;
            let stored = self
                .store
                .change(&self.db, self.module, patch, updated_by, if_match, entry)
                .await?;
            self.remember((self.now)(), &stored.value);
            Ok(stored)
        })
    }

    fn last_restore(&self) -> BoxFuture<'_, Result<Option<String>, Problem>> {
        Box::pin(self.store.last_restore(&self.db))
    }
}

/// The account of `principal`, who must be an instance administrator.
fn admin(principal: &Principal) -> Result<AccountId, Problem> {
    principal
        .account_id()
        .filter(|_| principal.is_instance_admin())
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The service of a module over no store at all; no test here reaches the database.
    fn service(now: impl Fn() -> Instant + Send + Sync + 'static) -> ModuleInstanceSettings {
        let db = Db::connect_lazy(&stube_db::DbSettings {
            url: "postgres://unused@127.0.0.1:1/unused".to_owned(),
            max_connections: 1,
            acquire_timeout: Duration::from_millis(1),
        })
        .unwrap();
        ModuleInstanceSettings::new("files", db, Arc::new(InstanceSettingsStore::new([])))
            .with_clock(now)
    }

    #[tokio::test]
    async fn a_cached_document_expires_after_five_seconds() {
        let start = Instant::now();
        let now = Arc::new(Mutex::new(start));
        let clock = Arc::clone(&now);
        let service = service(move || *clock.lock().unwrap());
        service.remember(start, &json!({"greeting": "hi"}));

        *now.lock().unwrap() = start + Duration::from_secs(4);
        assert_eq!(service.cached(), Some(json!({"greeting": "hi"})));
        *now.lock().unwrap() = start + Duration::from_secs(5);
        assert_eq!(service.cached(), None);
    }

    #[tokio::test]
    async fn an_older_read_does_not_replace_a_newer_document() {
        let start = Instant::now();
        let now = Arc::new(Mutex::new(start + Duration::from_secs(2)));
        let clock = Arc::clone(&now);
        let service = service(move || *clock.lock().unwrap());

        service.remember(start + Duration::from_secs(2), &json!({"greeting": "new"}));
        service.remember(start, &json!({"greeting": "old"}));

        assert_eq!(service.cached(), Some(json!({"greeting": "new"})));
    }
}
