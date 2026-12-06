//! The sign-in flow cookie (design D16, login step 2): what the callback
//! needs to finish a sign-in, sealed into a `SameSite=Lax` cookie, so no
//! database row exists before authentication.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use stube_sdk::sealer::Sealer;

/// The flow cookies' name prefix; the first 8 characters of `state` follow.
pub(crate) const PREFIX: &str = "__Host-stube_web_flow_";
/// The sealing purpose of flow cookies.
const SEAL_PURPOSE: &str = "stube/web-flow/v1";
/// How long a flow lives, in seconds.
pub(crate) const LIFETIME_SECS: i64 = 600;
/// The most flows a browser keeps at once.
pub(crate) const MAX_FLOWS: usize = 3;

/// Why the browser signs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Purpose {
    /// A new web session bound to a household.
    Household,
    /// Re-authentication for a `step-up-required` problem.
    StepUp,
    /// Consent to a module's scopes.
    Scope,
    /// The instance-administration token family.
    Admin,
}

impl Purpose {
    /// The `purpose` parameter; absent is `household`, unknown is `None`.
    pub(crate) fn parse(value: Option<&str>) -> Option<Self> {
        Some(match value {
            None | Some("household") => Self::Household,
            Some("step_up") => Self::StepUp,
            Some("scope") => Self::Scope,
            Some("admin") => Self::Admin,
            Some(_) => return None,
        })
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Household => "household",
            Self::StepUp => "step_up",
            Self::Scope => "scope",
            Self::Admin => "admin",
        }
    }
}

/// How the sign-in was opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    /// A top-level navigation that returns to `return_to`.
    Redirect,
    /// A popup that reports on `BroadcastChannel("stube-bff")` and closes.
    Popup,
}

impl Mode {
    /// The `mode` parameter; absent is `redirect`, unknown is `None`.
    pub(crate) fn parse(value: Option<&str>) -> Option<Self> {
        match value {
            None | Some("redirect") => Some(Self::Redirect),
            Some("popup") => Some(Self::Popup),
            Some(_) => None,
        }
    }
}

/// One sign-in in progress. `Debug` leaves out the verifier and nonce.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Flow {
    /// The OAuth `state`, base64url of 32 random bytes.
    pub state: String,
    /// The PKCE verifier.
    pub verifier: String,
    /// The `OpenID` Connect nonce.
    pub nonce: String,
    pub purpose: Purpose,
    pub mode: Mode,
    /// The validated return target.
    pub return_to: String,
    /// For every purpose but `household`, the SHA-256 (base64url) of the
    /// web session cookie `/bff/login` was sent with: the callback may
    /// arrive through a cross-site redirect chain, which does not carry the
    /// `SameSite=Strict` cookie.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// When the flow expires, in Unix seconds.
    pub exp: i64,
    /// When the flow started, in Unix milliseconds; orders flows started
    /// within one second.
    pub created_ms: i64,
}

impl std::fmt::Debug for Flow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Flow")
            .field("purpose", &self.purpose)
            .field("mode", &self.mode)
            .field("return_to", &self.return_to)
            .field("exp", &self.exp)
            .finish_non_exhaustive()
    }
}

impl Flow {
    /// The name of this flow's cookie.
    pub(crate) fn cookie_name(&self) -> String {
        cookie_name(&self.state)
    }

    /// The sealed cookie value.
    pub(crate) fn seal(&self, sealer: &dyn Sealer) -> Option<String> {
        let plaintext = serde_json::to_vec(self).ok()?;
        let ciphertext = sealer
            .seal(SEAL_PURPOSE, self.cookie_name().as_bytes(), &plaintext)
            .ok()?;
        Some(URL_SAFE_NO_PAD.encode(ciphertext))
    }

    /// The flow sealed in cookie `name`, if it opens and belongs to it.
    pub(crate) fn open(sealer: &dyn Sealer, name: &str, value: &str) -> Option<Self> {
        let ciphertext = URL_SAFE_NO_PAD.decode(value).ok()?;
        let plaintext = sealer
            .open(SEAL_PURPOSE, name.as_bytes(), &ciphertext)
            .ok()?;
        let flow: Self = serde_json::from_slice(&plaintext).ok()?;
        (flow.cookie_name() == name).then_some(flow)
    }
}

/// The cookie name of the flow with `state`.
pub(crate) fn cookie_name(state: &str) -> String {
    let short: String = state.chars().take(8).collect();
    format!("{PREFIX}{short}")
}
