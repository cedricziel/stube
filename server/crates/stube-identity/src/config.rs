//! The `[identity]` configuration section.

use serde::Deserialize;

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
    /// Days a deleted household is kept before it is purged.
    pub household_purge_after_days: u32,
}

impl IdentityConfig {
    /// The section path the server registers this type under.
    pub const SECTION: &'static str = "identity";
    /// The keys of the section that hold secrets.
    pub const SECRET_KEYS: &'static [&'static str] = &[];
}

impl Default for IdentityConfig {
    fn default() -> Self {
        Self {
            household_creation: HouseholdCreation::Admins,
            household_purge_after_days: 30,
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
        assert_eq!(empty.household_purge_after_days, 30);
        assert_eq!(empty, IdentityConfig::default());

        let anyone: IdentityConfig =
            serde_json::from_str(r#"{"household_creation":"anyone"}"#).unwrap();
        assert_eq!(anyone.household_creation, HouseholdCreation::Anyone);
    }
}
