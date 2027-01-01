//! Test-only helpers for exercising the real guarded outbound client locally.

use std::sync::Arc;

use ipnet::IpNet;

use crate::address::AddressPolicy;
use crate::egress::{BuildError, Egress, MAX_REDIRECTS, MAX_RESPONSE_BYTES, TIMEOUT};

pub use crate::test_server::{Body, Recorded, Reply, TestLookup, TestServer, loopback_ip, roots};

/// A policy that refuses `deny` and allows the loopback addresses of test servers.
#[must_use]
pub fn loopback_policy(deny: Vec<IpNet>) -> Arc<AddressPolicy> {
    Arc::new(AddressPolicy::for_test(deny, &[], true))
}

/// The real guarded client, trusting the test CA and using `lookup` for names.
///
/// # Errors
///
/// [`BuildError`] when the client cannot be built.
pub fn egress(lookup: Arc<TestLookup>, policy: Arc<AddressPolicy>) -> Result<Egress, BuildError> {
    Egress::with_policy(
        roots(),
        policy,
        lookup,
        TIMEOUT,
        MAX_RESPONSE_BYTES,
        MAX_REDIRECTS,
    )
}
