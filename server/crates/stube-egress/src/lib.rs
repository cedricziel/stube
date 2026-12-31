//! Guarded outbound HTTP for Stube (`calendar-ics-subscriptions` design decision 1).
//!
//! The crate owns the shared address rules, the checked resolver and the
//! guarded GET client used by modules and core crates.

pub mod address;
mod egress;
mod resolver;

#[cfg(test)]
mod test_server;

pub use address::{AddressPolicy, PolicyError, is_global, own_networks};
pub use egress::{
    BuildError, Egress, MAX_ACCEPT_BYTES, MAX_REDIRECTS, MAX_RESPONSE_BYTES, TIMEOUT,
};
pub use resolver::{CheckedResolver, LookupTimeout, NoAllowedAddress};
