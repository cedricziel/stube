//! Guarded outbound HTTP for Stube (`calendar-ics-subscriptions` design decision 1).
//!
//! The crate owns the shared address rules and the checked resolver used by
//! Identity and the `HttpOutbound` service.

pub mod address;
#[cfg(test)]
mod egress;
mod resolver;

pub use address::{AddressPolicy, PolicyError, is_global, own_networks};
pub use resolver::{CheckedResolver, LookupTimeout, NoAllowedAddress};
