//! Host-only automation parent carried by a household transaction
//! (household-workflows G8).
//!
//! The host stamps an optional parent on the [`HouseholdTx`] before module work uses
//! it; `core.jobs` and `core.events` writes read it from that transaction. No
//! task-local state is inherited by spawned work.

use stube_sdk::scope::HouseholdTx;
use uuid::Uuid;

#[derive(Debug, Default)]
struct Parent(Option<Uuid>);

/// Stamps `parent` on writes made through `tx`; host code only.
#[doc(hidden)]
pub fn set_parent(tx: &mut HouseholdTx, parent: Option<Uuid>) {
    tx.state::<Parent>().0 = parent;
}

/// The parent stamped on `tx`, if any.
pub(crate) fn parent(tx: &mut HouseholdTx) -> Option<Uuid> {
    tx.state::<Parent>().0
}
