//! Host-only automation parent carried by a household transaction
//! (household-workflows G8/G9).
//!
//! The host stamps an optional parent on the [`HouseholdTx`] before module work uses
//! it; `core.jobs` and `core.events` writes read it from that transaction. The state
//! lives in the SDK host-only transaction methods so scopes and jobs carry it across
//! spawned work without task-local state.

use stube_sdk::scope::HouseholdTx;
use uuid::Uuid;

/// Stamps `parent` on writes made through `tx`; host code only.
#[doc(hidden)]
pub fn set_parent(tx: &mut HouseholdTx, parent: Option<Uuid>) {
    tx.set_automation_parent(parent);
}

/// The parent stamped on `tx`, if any.
pub(crate) fn parent(tx: &mut HouseholdTx) -> Option<Uuid> {
    tx.automation_parent()
}
