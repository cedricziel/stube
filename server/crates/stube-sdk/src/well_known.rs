//! Well-known claims (R54): a module claims `/.well-known/<name>` for its protocol mount.

use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, into_result,
};

/// A claim on `/.well-known/<name>`, redirecting to the module's protocol mount (R54).
/// Serving it belongs to the gateway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WellKnownClaim {
    name: &'static str,
    target: &'static str,
}

impl WellKnownClaim {
    /// Claims `/.well-known/<name>` with a target under `/dav/<module>/`.
    #[must_use]
    pub const fn new(name: &'static str, target: &'static str) -> Self {
        Self { name, target }
    }

    /// The claimed name.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The redirect target.
    #[must_use]
    pub const fn target(&self) -> &'static str {
        self.target
    }
}

impl Contribution for WellKnownClaim {
    const KIND: &'static str = "well-known-claim";

    fn key(&self) -> Option<String> {
        Some(self.name.to_owned())
    }
}

/// Well-known names the core serves itself.
const CORE_WELL_KNOWN: [&str; 3] = ["stube", "openid-configuration", "security.txt"];

pub(crate) struct WellKnownClaimValidator;

impl ContributionValidator for WellKnownClaimValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let errors: Vec<ContributionError> = all
            .get::<WellKnownClaim>()
            .filter_map(|(module, claim)| {
                let reason = well_known_problem(module, claim)?;
                Some(ContributionError {
                    modules: vec![module],
                    kind: WellKnownClaim::KIND,
                    item: claim.name.to_owned(),
                    reason,
                })
            })
            .collect();
        into_result(errors)
    }
}

fn well_known_problem(module: &str, claim: &WellKnownClaim) -> Option<String> {
    let name = claim.name;
    let valid_name = name
        .as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        && name.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'.' | b'_')
        })
        && !name.contains("..");
    if !valid_name {
        return Some("the name must match `[a-z0-9][a-z0-9._-]*`".to_owned());
    }
    if CORE_WELL_KNOWN.contains(&name) || name.starts_with("oauth-") {
        return Some("the core serves this well-known name".to_owned());
    }
    let mount = format!("/dav/{module}/");
    // Only unreserved path characters: no percent-encoding, backslashes, queries,
    // fragments, spaces or controls that a client could resolve to another mount, and
    // nothing a `Location` header cannot carry.
    let plain = claim
        .target
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'.' | b'_' | b'~'));
    let dot_segment = claim.target.split('/').any(|s| s == "." || s == "..");
    if !claim.target.starts_with(&mount) || dot_segment || !plain {
        return Some(format!(
            "the target `{}` must be under `{mount}`",
            claim.target
        ));
    }
    None
}
