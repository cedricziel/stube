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
}

/// `[identity.app_links]` (design.md §6): the apps named in
/// `/.well-known/assetlinks.json` and `/.well-known/apple-app-site-association`.
/// Each platform is optional, but a platform's fields come together.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawAppLinks")]
#[non_exhaustive]
pub struct AppLinksConfig {
    /// The Android app, if any.
    pub android: Option<AndroidApp>,
    /// The iOS app, if any.
    pub ios: Option<IosApp>,
}

/// An Android app and the SHA-256 fingerprints of its signing certificates.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AndroidApp {
    /// The package name, such as `dev.stube.app`.
    pub package: String,
    /// Upper-case, colon-separated SHA-256 certificate fingerprints.
    pub sha256_fingerprints: Vec<String>,
}

/// An iOS app.
#[derive(Debug, Clone, PartialEq, Eq)]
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
struct RawAppLinks {
    android_package: Option<String>,
    #[serde(default)]
    android_sha256_fingerprints: Vec<String>,
    ios_team_id: Option<String>,
    ios_bundle_id: Option<String>,
}

impl TryFrom<RawAppLinks> for AppLinksConfig {
    type Error = String;

    fn try_from(raw: RawAppLinks) -> Result<Self, Self::Error> {
        let android = match (raw.android_package, raw.android_sha256_fingerprints) {
            (None, prints) if prints.is_empty() => None,
            (Some(package), prints) if !prints.is_empty() => {
                if !is_dotted_name(&package, |b| b == b'_') {
                    return Err(format!("android_package {package:?} is not a package name"));
                }
                let sha256_fingerprints = prints
                    .iter()
                    .map(|print| {
                        normalize_fingerprint(print).ok_or_else(|| {
                            format!("{print:?} is not a SHA-256 fingerprint (32 colon-separated hex bytes)")
                        })
                    })
                    .collect::<Result<_, _>>()?;
                Some(AndroidApp {
                    package,
                    sha256_fingerprints,
                })
            }
            _ => {
                return Err(
                    "android_package and android_sha256_fingerprints must be set together".into(),
                );
            }
        };
        let ios = match (raw.ios_team_id, raw.ios_bundle_id) {
            (None, None) => None,
            (Some(team_id), Some(bundle_id)) => {
                if team_id.len() != 10
                    || !team_id
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
                {
                    return Err(format!("ios_team_id {team_id:?} is not a team ID"));
                }
                if !is_dotted_name(&bundle_id, |b| b == b'-') {
                    return Err(format!("ios_bundle_id {bundle_id:?} is not a bundle ID"));
                }
                Some(IosApp { team_id, bundle_id })
            }
            _ => return Err("ios_team_id and ios_bundle_id must be set together".into()),
        };
        if android.is_none() && ios.is_none() {
            return Err("[identity.app_links] names no app".into());
        }
        Ok(Self { android, ios })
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
    let bytes: Vec<&str> = print.split(':').collect();
    (bytes.len() == 32
        && bytes
            .iter()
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
