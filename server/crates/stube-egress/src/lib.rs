//! Guarded outbound HTTP for Stube (`calendar-ics-subscriptions` design decision 1).
//!
//! The crate owns the shared address rules and the checked resolver used by
//! Identity and the [`HttpOutbound`](stube_sdk::HttpOutbound) service. It
//! accepts only `https` on port 443 without credentials, refuses every
//! non-global address, the process's own networks and the operator's deny list,
//! follows at most three redirects with every hop checked anew, and bounds time
//! and response size.

pub mod address;
pub mod config;
mod egress;
mod resolver;

#[cfg(any(test, feature = "testing"))]
pub mod test_server;
#[cfg(feature = "testing")]
pub mod testing;

pub use address::{AddressPolicy, PolicyError, is_global, own_networks};
pub use config::{HttpOutboundConfig, SECRET_KEYS, SECTION};
pub use egress::{
    BuildError, Egress, MAX_ACCEPT_BYTES, MAX_REDIRECTS, MAX_RESPONSE_BYTES, TIMEOUT,
};
pub use resolver::{CheckedResolver, LookupTimeout, NoAllowedAddress};
