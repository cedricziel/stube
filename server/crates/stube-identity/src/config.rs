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
    /// `[identity.app_links]`: the signed first-party apps that may claim
    /// the `stube-app` redirect from this host. Unset on every instance but
    /// the app-link domain.
    pub app_links: Option<AppLinksConfig>,
    /// Networks outbound fetches (Client ID Metadata Documents, upstream
    /// discovery) must never reach, besides the non-global ranges and the
    /// instance's own interface networks: on a home network, the delegated
    /// IPv6 prefix and the router's public IPv4 address.
    pub egress_deny: Vec<ipnet::IpNet>,
}

/// `[identity.app_links]` (design.md §6): the signed apps named in
/// `/.well-known/assetlinks.json` (`[[identity.app_links.android]]`) and
/// `/.well-known/apple-app-site-association` (`[[identity.app_links.ios]]`).
/// A section that names no app is refused, so a misspelt table header does
/// not silently publish nothing.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawAppLinks")]
#[non_exhaustive]
pub struct AppLinksConfig {
    /// Android apps.
    pub android: Vec<AndroidApp>,
    /// iOS apps.
    pub ios: Vec<IosApp>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAppLinks {
    #[serde(default)]
    android: Vec<AndroidApp>,
    #[serde(default)]
    ios: Vec<IosApp>,
}

impl TryFrom<RawAppLinks> for AppLinksConfig {
    type Error = &'static str;

    fn try_from(raw: RawAppLinks) -> Result<Self, Self::Error> {
        if raw.android.is_empty() && raw.ios.is_empty() {
            return Err("[identity.app_links] names no [[android]] or [[ios]] app");
        }
        Ok(Self {
            android: raw.android,
            ios: raw.ios,
        })
    }
}

/// An Android app and the SHA-256 fingerprints of its signing certificates.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawAndroidApp")]
#[non_exhaustive]
pub struct AndroidApp {
    /// The package name, such as `dev.stube.app`.
    pub package: String,
    /// Upper-case, colon-separated SHA-256 certificate fingerprints.
    pub sha256_fingerprints: Vec<String>,
}

/// An iOS app.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawIosApp")]
#[non_exhaustive]
pub struct IosApp {
    /// The Apple developer team ID (10 characters).
    pub team_id: String,
    /// The bundle ID, such as `dev.stube.app`.
    pub bundle_id: String,
}

impl IosApp {
    /// The app ID: `<team>.<bundle>`.
    #[must_use]
    pub fn app_id(&self) -> String {
        format!("{}.{}", self.team_id, self.bundle_id)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAndroidApp {
    package: String,
    sha256_fingerprints: Vec<String>,
}

impl TryFrom<RawAndroidApp> for AndroidApp {
    type Error = String;

    fn try_from(raw: RawAndroidApp) -> Result<Self, Self::Error> {
        // Android: every segment starts with a letter.
        if !is_dotted_name(&raw.package, |b| b == b'_')
            || raw
                .package
                .split('.')
                .any(|label| !label.starts_with(|c: char| c.is_ascii_alphabetic()))
        {
            return Err(format!("{:?} is not an Android package name", raw.package));
        }
        if raw.sha256_fingerprints.is_empty() {
            return Err("an Android app needs at least one sha256_fingerprints entry".into());
        }
        let sha256_fingerprints = raw
            .sha256_fingerprints
            .iter()
            .map(|print| {
                normalize_fingerprint(print).ok_or_else(|| {
                    format!("{print:?} is not a SHA-256 fingerprint (32 colon-separated hex bytes)")
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            package: raw.package,
            sha256_fingerprints,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawIosApp {
    team_id: String,
    bundle_id: String,
}

impl TryFrom<RawIosApp> for IosApp {
    type Error = String;

    fn try_from(raw: RawIosApp) -> Result<Self, Self::Error> {
        if raw.team_id.len() != 10
            || !raw
                .team_id
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        {
            return Err(format!("{:?} is not an Apple team ID", raw.team_id));
        }
        if !is_dotted_name(&raw.bundle_id, |b| b == b'-') {
            return Err(format!("{:?} is not a bundle ID", raw.bundle_id));
        }
        Ok(Self {
            team_id: raw.team_id,
            bundle_id: raw.bundle_id,
        })
    }
}

/// Two or more dot-separated labels of ASCII letters, digits and the
/// extra bytes `extra` allows.
fn is_dotted_name(name: &str, extra: impl Fn(u8) -> bool) -> bool {
    name.contains('.')
        && name.split('.').all(|label| {
            !label.is_empty() && label.bytes().all(|b| b.is_ascii_alphanumeric() || extra(b))
        })
}

/// `AB:CD:…` with 32 hex bytes, upper-cased.
fn normalize_fingerprint(print: &str) -> Option<String> {
    (print.split(':').count() == 32
        && print
            .split(':')
            .all(|b| b.len() == 2 && b.bytes().all(|c| c.is_ascii_hexdigit())))
    .then(|| print.to_ascii_uppercase())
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
            app_links: None,
            egress_deny: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_app_links_are_refused() {
        let print = ["ab"; 32].join(":");
        let ok: AppLinksConfig = serde_json::from_value(serde_json::json!({
            "android": [{"package": "dev.stube.app", "sha256_fingerprints": [print]}],
            "ios": [{"team_id": "ABCDE12345", "bundle_id": "dev.stube.app"}],
        }))
        .unwrap();
        assert_eq!(
            ok.android[0].sha256_fingerprints,
            [print.to_ascii_uppercase()]
        );
        for bad in [
            serde_json::json!({"android": [{"package": "dev.stube.app"}]}),
            serde_json::json!({"android": [{"package": "dev.stube.app", "sha256_fingerprints": []}]}),
            serde_json::json!({"android": [{"package": "dev.stube.app", "sha256_fingerprints": ["14:6D"]}]}),
            serde_json::json!({"android": [{"package": "not a package", "sha256_fingerprints": [print]}]}),
            serde_json::json!({"ios": [{"team_id": "ABCDE12345"}]}),
            serde_json::json!({"ios": [{"team_id": "short", "bundle_id": "dev.stube.app"}]}),
            serde_json::json!({"ios": [{"team_id": "ABCDE12345", "bundle_id": "dev stube"}]}),
            serde_json::json!({"windows": []}),
            serde_json::json!({}),
            serde_json::json!({"android": [{"package": "org.58lab.app", "sha256_fingerprints": [print]}]}),
            serde_json::json!({"android": [{"package": "_dev.app", "sha256_fingerprints": [print]}]}),
        ] {
            assert!(
                serde_json::from_value::<AppLinksConfig>(bad.clone()).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn household_creation_defaults_to_admins() {
        let empty: IdentityConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.household_creation, HouseholdCreation::Admins);
        assert_eq!(empty.household_purge_after_days.get(), 30);
        assert_eq!(empty, IdentityConfig::default());
        assert_eq!(empty.forwarded_header, ForwardedHeader::XForwardedFor);
        let deny: IdentityConfig =
            serde_json::from_str(r#"{"egress_deny":["2a02:810d::/48","203.0.113.7/32"]}"#).unwrap();
        assert_eq!(deny.egress_deny.len(), 2);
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
