//! The `[identity]` configuration section.

use std::num::NonZeroU16;

use serde::Deserialize;

pub use crate::authn::ip::ForwardedHeader;

use crate::oauth::clients::{APP_CALLBACK_PATH, APP_GENERAL_CALLBACK_PATH};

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
    #[serde(
        default,
        deserialize_with = "stube_egress::config::deserialize_ip_nets"
    )]
    pub egress_deny: Vec<ipnet::IpNet>,
}

/// `[identity.app_links]` (design.md §6): the signed apps named in
/// `/.well-known/assetlinks.json` and `/.well-known/apple-app-site-association`.
///
/// Each `[[identity.app_links.app]]` entry is one app: its Android package with
/// signing fingerprints and/or its iOS team and bundle ID, and the callback path
/// it claims on the app-link host. The older `[[identity.app_links.android]]`
/// and `[[identity.app_links.ios]]` tables still parse; they claim
/// [`APP_CALLBACK_PATH`] and are what a single-app section used before the apps
/// claimed one path each. A section that names no app is refused, so a misspelt
/// table header does not silently publish nothing.
///
/// `deep_links = true` also lists `/app/*` for the General iOS app (mobile-apps
/// amendment A2); see [`AppLinksConfig::deep_links`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawAppLinks")]
#[non_exhaustive]
pub struct AppLinksConfig {
    /// The apps: the `[[app]]` entries first, then the single-platform tables.
    pub apps: Vec<LinkedApp>,
    /// Whether the Apple association file also lists `/app/*` for the General
    /// iOS app (the app whose `callback_path` is
    /// [`APP_GENERAL_CALLBACK_PATH`]), so a household with its own app-link
    /// domain opens web links in Hub. Off unless set; the Android file and
    /// every other app are unaffected, because Android binds paths in the
    /// app's own intent filter.
    pub deep_links: bool,
}

/// One signed app and the callback path the app-link host serves it on.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct LinkedApp {
    /// The path the app claims, such as
    /// [`crate::oauth::clients::APP_PHOTOS_CALLBACK_PATH`].
    pub callback_path: String,
    /// The Android app, when it ships on Android.
    pub android: Option<AndroidApp>,
    /// The iOS app, when it ships on iOS.
    pub ios: Option<IosApp>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAppLinks {
    #[serde(default)]
    deep_links: bool,
    #[serde(default)]
    android: Vec<AndroidApp>,
    #[serde(default)]
    ios: Vec<IosApp>,
    #[serde(default)]
    app: Vec<RawLinkedApp>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLinkedApp {
    callback_path: String,
    #[serde(default)]
    android: Option<AndroidApp>,
    #[serde(default)]
    ios: Option<IosApp>,
}

impl TryFrom<RawAppLinks> for AppLinksConfig {
    type Error = String;

    fn try_from(raw: RawAppLinks) -> Result<Self, Self::Error> {
        let mut apps = Vec::with_capacity(raw.app.len() + raw.android.len() + raw.ios.len());
        for app in raw.app {
            if app.android.is_none() && app.ios.is_none() {
                return Err(
                    "an [[identity.app_links.app]] entry names no android or ios app".into(),
                );
            }
            apps.push(LinkedApp {
                callback_path: app.callback_path,
                android: app.android,
                ios: app.ios,
            });
        }
        for android in raw.android {
            apps.push(LinkedApp {
                callback_path: APP_CALLBACK_PATH.to_owned(),
                android: Some(android),
                ios: None,
            });
        }
        for ios in raw.ios {
            apps.push(LinkedApp {
                callback_path: APP_CALLBACK_PATH.to_owned(),
                android: None,
                ios: Some(ios),
            });
        }
        if apps.is_empty() {
            return Err("[identity.app_links] names no [[app]], [[android]] or [[ios]] app".into());
        }
        // One path belongs to one app: the operating system otherwise delivers
        // the code to whichever app it picks, which is what per-app paths exist
        // to prevent.
        for (index, app) in apps.iter().enumerate() {
            if !is_callback_path(&app.callback_path) {
                return Err(format!(
                    "{:?} is not a callback path such as {APP_CALLBACK_PATH}",
                    app.callback_path
                ));
            }
            if app.ios.is_none() {
                continue;
            }
            if let Some(other) = apps[..index]
                .iter()
                .find(|other| other.ios.is_some() && other.callback_path == app.callback_path)
            {
                return Err(format!(
                    "callback_path {:?} is claimed by two iOS apps ({}, {})",
                    app.callback_path,
                    other.ios.as_ref().map_or_else(String::new, IosApp::app_id),
                    app.ios.as_ref().map_or_else(String::new, IosApp::app_id),
                ));
            }
        }
        if raw.deep_links
            && !apps
                .iter()
                .any(|app| app.ios.is_some() && app.callback_path == APP_GENERAL_CALLBACK_PATH)
        {
            return Err(format!(
                "deep_links = true needs an iOS app whose callback_path is \
                 {APP_GENERAL_CALLBACK_PATH}; none is configured"
            ));
        }
        Ok(Self {
            apps,
            deep_links: raw.deep_links,
        })
    }
}

/// Whether `path` is an absolute URL path: one segment list, no wildcard, no
/// query or fragment, no traversal.
///
/// The Apple association file treats `*` as a wildcard across `/`, so a path
/// that carried one would claim every other app's path.
fn is_callback_path(path: &str) -> bool {
    path.starts_with('/')
        && !path[1..].is_empty()
        && !path.contains([' ', '*', '?', '#'])
        && !path.split('/').any(|segment| segment == "..")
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
            ok.apps[0].android.as_ref().unwrap().package,
            "dev.stube.app"
        );
        assert_eq!(
            ok.apps[0].android.as_ref().unwrap().sha256_fingerprints,
            [print.to_ascii_uppercase()]
        );
        assert_eq!(ok.apps[0].callback_path, "/oauth/app-callback");
        for bad in [
            serde_json::json!({"android": [{"package": "dev.stube.app"}]}),
            serde_json::json!({"android": [{"package": "dev.stube.app", "sha256_fingerprints": []}]}),
            serde_json::json!({"android": [{"package": "dev.stube.app", "sha256_fingerprints": ["14:6D"]}]}),
            serde_json::json!({"android": [{"package": "not a package", "sha256_fingerprints": [print]}]}),
            serde_json::json!({"ios": [{"team_id": "ABCDE12345"}]}),
            serde_json::json!({"ios": [{"team_id": "short", "bundle_id": "dev.stube.app"}]}),
            serde_json::json!({"ios": [{"team_id": "ABCDE12345", "bundle_id": "dev stube"}]}),
            serde_json::json!({"windows": []}),
            serde_json::json!({"app": [{"callback_path": "/oauth/app-callback/*",
                "ios": {"team_id": "ABCDE12345", "bundle_id": "dev.stube.app"}}]}),
            serde_json::json!({"app": [{"callback_path": "photos",
                "android": {"package": "dev.stube.photos", "sha256_fingerprints": [print]}}]}),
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
    fn single_app_section_still_parses() {
        // The section an instance wrote before the apps claimed a path each:
        // one app per platform, no `[[app]]` entry.
        let print = ["ab"; 32].join(":");
        let links: AppLinksConfig = serde_json::from_value(serde_json::json!({
            "android": [{"package": "dev.stube.app", "sha256_fingerprints": [print]}],
            "ios": [{"team_id": "ABCDE12345", "bundle_id": "dev.stube.app"}],
        }))
        .unwrap();
        assert_eq!(links.apps.len(), 2);
        assert!(
            links
                .apps
                .iter()
                .all(|app| app.callback_path == "/oauth/app-callback")
        );
        assert!(links.apps.iter().any(|app| app.android.is_some()));
        assert!(links.apps.iter().any(|app| app.ios.is_some()));

        // Two iOS apps on one path are refused: the OS would deliver the code
        // to whichever app it picks.
        let err = serde_json::from_value::<AppLinksConfig>(serde_json::json!({
            "ios": [
                {"team_id": "ABCDE12345", "bundle_id": "dev.stube.photos"},
                {"team_id": "ABCDE12345", "bundle_id": "dev.stube.general"},
            ],
        }))
        .unwrap_err()
        .to_string();
        assert!(err.contains("claimed by two iOS apps"), "{err}");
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
        for value in [
            r#"{"egress_deny":""}"#,
            r#"{"egress_deny":"[]"}"#,
            r#"{"egress_deny":[]}"#,
        ] {
            let empty: IdentityConfig = serde_json::from_str(value).unwrap();
            assert!(empty.egress_deny.is_empty(), "{value}");
        }
        for value in [
            r#"{"egress_deny":"not-a-network"}"#,
            r#"{"egress_deny":["not-a-network"]}"#,
        ] {
            assert!(
                serde_json::from_str::<IdentityConfig>(value).is_err(),
                "{value}"
            );
        }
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
