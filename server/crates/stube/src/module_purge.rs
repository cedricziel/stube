//! Removing a household's data of one module (core-foundation group 18, design D14).

use stube_sdk::scope::HouseholdTx;
use stube_sdk::{ModuleCtx, Problem, PurgeHook, default_purge};

/// Removes `module`'s data of `tx`'s household: with `hook`, run in the module's context,
/// when the module contributes one and with the default purge otherwise, and in both
/// cases the module's search rows and the household's settings of the module.
///
/// # Errors
///
/// Whatever the hook returns and `internal` when the database fails; `tx` must then roll
/// back.
pub async fn purge_data(
    tx: &mut HouseholdTx,
    module: &str,
    hook: Option<(&dyn PurgeHook, &ModuleCtx)>,
) -> Result<(), Problem> {
    match hook {
        Some((hook, ctx)) => hook.purge(ctx, tx).await?,
        None => default_purge(tx, module).await?,
    }
    // Here and not after the event: the module may be on again by then.
    stube_search::purge_module(tx, module).await?;
    stube_db::settings::delete_module(tx, module).await
}
