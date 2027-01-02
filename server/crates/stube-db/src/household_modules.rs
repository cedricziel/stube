//! `core.household_modules` and the [`HouseholdModules`] service (design
//! D14).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::scope::module_lock_name;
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

impl ModuleAvailability {
    /// The effective value given the household's choice, if any.
    #[must_use]
    pub fn effective(&self, choice: Option<bool>) -> bool {
        self.instance_enabled && self.household_choice(choice)
    }

    /// The household's own value: its stored choice, else the manifest default.
    /// What deletes data for good asks this, because a module off only on the
    /// instance comes back with its data.
    #[must_use]
    pub fn household_choice(&self, choice: Option<bool>) -> bool {
        choice.unwrap_or(self.default_enabled)
    }
}

/// One household's cache entry. `generation` grows on every invalidation,
/// so a read that started before a write cannot store its stale result.
#[derive(Debug, Default)]
struct Entry {
    generation: u64,
    loaded: Option<(Instant, BTreeSet<String>)>,
}

/// Household module choices in `core.household_modules`, with a per-household
/// cache invalidated in-process on write.
///
/// A cache miss reads on its own pooled connection: callers holding a
/// transaction need one more connection for it.
#[derive(Debug)]
pub struct HouseholdModulesStore {
    db: Db,
    modules: BTreeMap<String, ModuleAvailability>,
    cache: Mutex<HashMap<HouseholdId, Entry>>,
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

    /// How the instance configures `module`.
    ///
    /// # Errors
    ///
    /// `not-found` for a module that is not compiled in.
    pub fn availability(&self, module: &str) -> Result<&ModuleAvailability, Problem> {
        self.modules
            .get(module)
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))
    }

    /// Locks the household's choice for `module` for the rest of `tx`, so
    /// toggles and purges of one module in one household serialize, and
    /// returns the stored choice, if any.
    ///
    /// # Errors
    ///
    /// `internal` when the database fails.
    pub async fn lock(&self, tx: &mut HouseholdTx, module: &str) -> Result<Option<bool>, Problem> {
        let household = tx.household();
        // A transaction-scoped advisory lock works whether or not the row
        // exists yet, without storing a choice the household did not make.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(module_lock_name(household, module))
            .execute(tx.conn())
            .await
            .map_err(internal)?;
        self.choice(tx, module).await
    }

    /// The household's stored choice for `module`, if any, read without [`Self::lock`].
    ///
    /// # Errors
    ///
    /// `internal` when the database fails.
    pub async fn choice(
        &self,
        tx: &mut HouseholdTx,
        module: &str,
    ) -> Result<Option<bool>, Problem> {
        sqlx::query_scalar(
            "SELECT enabled FROM core.household_modules WHERE household_id = $1 AND module_id = $2",
        )
        .bind(tx.household())
        .bind(module)
        .fetch_optional(tx.conn())
        .await
        .map_err(internal)
    }

    /// Records the household's choice for `module` in `tx`, the household's
    /// transaction, and returns whether the effective value changed (a module
    /// the instance disabled stays off). Events about the change belong in
    /// the same transaction; finish it with [`Self::commit`].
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
        let availability = self.availability(module)?;
        let previous = self.lock(tx, module).await?;
        sqlx::query(
            "INSERT INTO core.household_modules \
               (household_id, module_id, enabled, updated_by, updated_at) \
             VALUES ($1, $2, $3, $4, clock_timestamp()) \
             ON CONFLICT (household_id, module_id) DO UPDATE \
             SET enabled = EXCLUDED.enabled, updated_at = EXCLUDED.updated_at, \
                 updated_by = EXCLUDED.updated_by",
        )
        .bind(tx.household())
        .bind(module)
        .bind(enabled)
        .bind(updated_by)
        .execute(tx.conn())
        .await
        .map_err(internal)?;
        // Reads that start now must not cache what they see before commit.
        self.invalidate(tx.household());
        Ok(availability.effective(previous) != availability.effective(Some(enabled)))
    }

    /// Commits a transaction that recorded choices and drops the household's
    /// cached set, so this process sees the change at once.
    ///
    /// # Errors
    ///
    /// As [`HouseholdTx::commit`].
    pub async fn commit(&self, tx: HouseholdTx) -> Result<(), Problem> {
        let household = tx.household();
        let result = tx.commit().await;
        self.invalidate(household);
        result
    }

    fn invalidate(&self, household: HouseholdId) {
        if let Ok(mut cache) = self.cache.lock() {
            let entry = cache.entry(household).or_default();
            entry.generation += 1;
            entry.loaded = None;
        }
    }

    async fn load(&self, household: HouseholdId) -> Result<BTreeSet<String>, Problem> {
        let generation = {
            let Ok(cache) = self.cache.lock() else {
                return Err(Problem::core(CoreProblem::Internal));
            };
            let entry = cache.get(&household);
            if let Some((loaded, set)) = entry.and_then(|e| e.loaded.as_ref())
                && loaded.elapsed() < CACHE_TTL
            {
                return Ok(set.clone());
            }
            entry.map_or(0, |e| e.generation)
        };
        let choices = self.choices(household).await.map_err(problem)?;
        let set: BTreeSet<String> = self
            .modules
            .values()
            .filter(|m| m.effective(choices.get(&m.id).copied()))
            .map(|m| m.id.clone())
            .collect();
        if let Ok(mut cache) = self.cache.lock() {
            cache.retain(|_, e| {
                e.generation > 0
                    || e.loaded
                        .as_ref()
                        .is_some_and(|(t, _)| t.elapsed() < CACHE_TTL)
            });
            let entry = cache.entry(household).or_default();
            if entry.generation == generation {
                entry.loaded = Some((Instant::now(), set.clone()));
            }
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

/// Pool exhaustion is overload (`not-ready`, retryable); anything else is
/// logged and `internal`.
fn problem(error: DbError) -> Problem {
    match error {
        DbError::Sqlx(sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed) => {
            Problem::core(CoreProblem::NotReady)
        }
        DbError::Sqlx(error) => internal(error),
        error => {
            tracing::error!(%error, "household module choices failed");
            Problem::core(CoreProblem::Internal)
        }
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(internal)`, which passes the error by value"
)]
fn internal(error: sqlx::Error) -> Problem {
    stube_sdk::database::note(&error);
    tracing::error!(%error, "household module choices failed");
    Problem::core(CoreProblem::Internal)
}
