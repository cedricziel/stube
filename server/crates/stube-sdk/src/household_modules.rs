//! Which modules a household has on (design D14).

use std::collections::BTreeSet;

use crate::BoxFuture;
use crate::ids::HouseholdId;
use crate::problem::Problem;

/// Whether a module is on for a household: off when the instance disabled
/// it, else the household's choice, else the module's default. Routes,
/// protocol mounts, MCP listings, jobs, events and search check it; a
/// change is seen everywhere within 5 seconds.
pub trait HouseholdModules: Send + Sync {
    /// Whether `module` is on for `household`; `false` for unknown modules.
    fn is_enabled<'a>(
        &'a self,
        household: HouseholdId,
        module: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>>;

    /// The ids of every module on for `household`.
    fn enabled_set(
        &self,
        household: HouseholdId,
    ) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>>;
}
