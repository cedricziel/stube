//! The `[identity]` configuration section.

use std::num::NonZeroU16;

use serde::Deserialize;

pub use crate::authn::ip::ForwardedHeader;

/// Who may create households through `POST /api/v1/households`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HouseholdCreation {
    /// Only instance admins.
    #[default]
    Admins,
    /// Every account.
    Anyone,
}

/// `[identity]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct IdentityConfig {
    /// Who may create households.
    pub household_creation: HouseholdCreation,
    /// Days a deleted household is kept before it is purged; at least 1, so
    /// a deletion always has a grace period.
    pub household_purge_after_days: NonZeroU16,
    /// The forwarding header the proxies in `server.trusted_proxies` write
    /// (`x-forwarded-for` or `forwarded`); only that one is read.
    pub forwarded_header: ForwardedHeader,
}

impl IdentityConfig {
    /// The section path the server registers this type under.
    pub const SECTION: &'static str = "identity";
    /// The keys of the section that hold secrets, redacted from logs and
    /// errors. Add a key here when it gains a secret field.
    pub const SECRET_KEYS: &'static [&'static str] = &[];
}

impl Default for IdentityConfig {
    fn default() -> Self {
        Self {
            household_creation: HouseholdCreation::default(),
            household_purge_after_days: NonZeroU16::MIN.saturating_add(29),
            forwarded_header: ForwardedHeader::XForwardedFor,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn household_creation_defaults_to_admins() {
        let empty: IdentityConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.household_creation, HouseholdCreation::Admins);
        assert_eq!(empty.household_purge_after_days.get(), 30);
        assert_eq!(empty, IdentityConfig::default());
        assert_eq!(empty.forwarded_header, ForwardedHeader::XForwardedFor);
        let forwarded: IdentityConfig =
            serde_json::from_str(r#"{"forwarded_header":"forwarded"}"#).unwrap();
        assert_eq!(forwarded.forwarded_header, ForwardedHeader::Forwarded);

        let anyone: IdentityConfig =
            serde_json::from_str(r#"{"household_creation":"anyone"}"#).unwrap();
        assert_eq!(anyone.household_creation, HouseholdCreation::Anyone);

        for bad in [
            r#"{"household_purge_after_days":0}"#,
            r#"{"household_purge_after_days":65536}"#,
        ] {
            assert!(
                serde_json::from_str::<IdentityConfig>(bad).is_err(),
                "{bad}"
            );
        }
    }
}
