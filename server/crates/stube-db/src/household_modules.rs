//! `core.household_modules` and the [`HouseholdModules`] service (design
//! D14).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{AccountId, BoxFuture, HouseholdId};

use crate::{Db, DbError};

/// How long a household's enabled set is reused before it is read again;
/// other processes see a change within this bound.
const CACHE_TTL: Duration = Duration::from_secs(5);

/// A compiled-in module and how the instance configures it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleAvailability {
    /// The module id.
    pub id: String,
    /// `Manifest.default_enabled`: on for households that made no choice.
    pub default_enabled: bool,
    /// `[modules.<id>] enabled`: off here means off for every household.
    pub instance_enabled: bool,
}

/// Household module choices in `core.household_modules`, with a per-household
/// cache invalidated in-process on write.
#[derive(Debug)]
pub struct HouseholdModulesStore {
    db: Db,
    modules: BTreeMap<String, ModuleAvailability>,
    cache: Mutex<HashMap<HouseholdId, (Instant, BTreeSet<String>)>>,
}

impl HouseholdModulesStore {
    /// A store deciding over `modules`, the compiled-in modules.
    pub fn new(db: Db, modules: impl IntoIterator<Item = ModuleAvailability>) -> Self {
        Self {
            db,
            modules: modules.into_iter().map(|m| (m.id.clone(), m)).collect(),
            cache: Mutex::new(HashMap::new()),
        }
    }

    /// Records the household's choice for `module` in `tx`, the household's
    /// transaction, and returns whether the effective value changed (a module
    /// the instance disabled stays off). Events about the change belong in
    /// the same transaction.
    ///
    /// # Errors
    ///
    /// `not-found` for a module that is not compiled in, `internal` when the
    /// database fails.
    pub async fn set(
        &self,
        tx: &mut HouseholdTx,
        module: &str,
        enabled: bool,
        updated_by: Option<AccountId>,
    ) -> Result<bool, Problem> {
        let availability = self
            .modules
            .get(module)
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
        let household = tx.household();
        let previous: Option<bool> = sqlx::query_scalar(
            "SELECT enabled FROM core.household_modules \
             WHERE household_id = $1 AND module_id = $2 FOR UPDATE",
        )
        .bind(household)
        .bind(module)
        .fetch_optional(tx.conn())
        .await
        .map_err(internal)?;
        sqlx::query(
            "INSERT INTO core.household_modules (household_id, module_id, enabled, updated_by) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (household_id, module_id) DO UPDATE \
             SET enabled = EXCLUDED.enabled, updated_at = now(), updated_by = EXCLUDED.updated_by",
        )
        .bind(household)
        .bind(module)
        .bind(enabled)
        .bind(updated_by)
        .execute(tx.conn())
        .await
        .map_err(internal)?;
        self.invalidate(household);
        Ok(availability.effective(previous) != availability.effective(Some(enabled)))
    }

    fn invalidate(&self, household: HouseholdId) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.remove(&household);
        }
    }

    async fn load(&self, household: HouseholdId) -> Result<BTreeSet<String>, Problem> {
        if let Ok(cache) = self.cache.lock()
            && let Some((loaded, set)) = cache.get(&household)
            && loaded.elapsed() < CACHE_TTL
        {
            return Ok(set.clone());
        }
        let choices = self.choices(household).await.map_err(|e| match e {
            DbError::Sqlx(e) => internal(e),
            _ => Problem::core(CoreProblem::Internal),
        })?;
        let set: BTreeSet<String> = self
            .modules
            .values()
            .filter(|m| m.effective(choices.get(&m.id).copied()))
            .map(|m| m.id.clone())
            .collect();
        if let Ok(mut cache) = self.cache.lock() {
            cache.insert(household, (Instant::now(), set.clone()));
        }
        Ok(set)
    }

    async fn choices(&self, household: HouseholdId) -> Result<BTreeMap<String, bool>, DbError> {
        let mut tx = self.db.instance_tx().await?;
        let rows: Vec<(String, bool)> = sqlx::query_as(
            "SELECT module_id, enabled FROM core.household_modules WHERE household_id = $1",
        )
        .bind(household)
        .fetch_all(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(rows.into_iter().collect())
    }
}

impl ModuleAvailability {
    /// The effective value given the household's choice, if any.
    fn effective(&self, choice: Option<bool>) -> bool {
        self.instance_enabled && choice.unwrap_or(self.default_enabled)
    }
}

impl HouseholdModules for HouseholdModulesStore {
    fn is_enabled<'a>(
        &'a self,
        household: HouseholdId,
        module: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        Box::pin(async move { Ok(self.load(household).await?.contains(module)) })
    }

    fn enabled_set(
        &self,
        household: HouseholdId,
    ) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        Box::pin(self.load(household))
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(internal)`, which passes the error by value"
)]
fn internal(error: sqlx::Error) -> Problem {
    tracing::error!(%error, "household module choices failed");
    Problem::core(CoreProblem::Internal)
}
