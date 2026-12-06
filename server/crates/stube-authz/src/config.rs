//! The `[authz]` configuration section (design D17).

use std::num::NonZeroU32;

use serde::Deserialize;

/// `[authz]`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct AuthzConfig {
    /// Days audit entries are kept before the daily prune deletes them; at least 1.
    pub audit_retention_days: NonZeroU32,
}

impl AuthzConfig {
    /// The section path the server registers this type under.
    pub const SECTION: &'static str = "authz";
    /// The keys of the section that hold secrets.
    pub const SECRET_KEYS: &'static [&'static str] = &[];
}

impl Default for AuthzConfig {
    fn default() -> Self {
        Self {
            audit_retention_days: NonZeroU32::MIN.saturating_add(364),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_defaults_to_365_and_rejects_zero() {
        let empty: AuthzConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.audit_retention_days.get(), 365);
        assert_eq!(empty, AuthzConfig::default());
        let one: AuthzConfig = serde_json::from_str(r#"{"audit_retention_days":1}"#).unwrap();
        assert_eq!(one.audit_retention_days.get(), 1);
        assert!(serde_json::from_str::<AuthzConfig>(r#"{"audit_retention_days":0}"#).is_err());
    }
}
