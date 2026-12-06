//! Opaque tokens sealed to one caller: pagination cursors (design §10) and sync states
//! (§11). A token is AEAD ciphertext under a key derived for its purpose and the
//! household, bound to the caller (account or share link), household, a
//! length-prefixed label and a tail, and encoded as base64url without padding.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use stube_sdk::sealer::{DerivedKey, Sealer};
use stube_sdk::{CoreProblem, Principal, Problem};
use uuid::Uuid;

/// The key and associated data that seal and open one caller's tokens.
pub(crate) struct Binding {
    key: DerivedKey,
    aad: Vec<u8>,
}

impl Binding {
    /// The binding for `principal` in `household`; `None` for a caller with neither
    /// account nor link, for whom no token is ever valid.
    pub(crate) fn new(
        sealer: &dyn Sealer,
        purpose: &str,
        household: Uuid,
        principal: &Principal,
        label: &str,
        tail: &[u8],
    ) -> Option<Self> {
        let caller = principal
            .account_id()
            .map(|account| account.uuid())
            .or_else(|| principal.link_id().map(stube_sdk::GlobalId::uuid))?;
        let mut aad = Vec::with_capacity(16 + 16 + 4 + label.len() + tail.len());
        aad.extend_from_slice(caller.as_bytes());
        aad.extend_from_slice(household.as_bytes());
        aad.extend_from_slice(&u32::try_from(label.len()).ok()?.to_be_bytes());
        aad.extend_from_slice(label.as_bytes());
        aad.extend_from_slice(tail);
        Some(Self {
            key: sealer.derive(purpose, household.as_bytes()),
            aad,
        })
    }

    /// `plaintext` sealed as a token.
    pub(crate) fn seal(&self, plaintext: &[u8]) -> Result<String, Problem> {
        let sealed = self
            .key
            .seal(&self.aad, plaintext)
            .map_err(|e| Problem::internal(&e))?;
        Ok(URL_SAFE_NO_PAD.encode(sealed))
    }

    /// The plaintext of a token sealed with this binding; `None` for any other.
    pub(crate) fn open(&self, token: &str) -> Option<Vec<u8>> {
        let sealed = URL_SAFE_NO_PAD.decode(token).ok()?;
        self.key.open(&self.aad, &sealed).ok()
    }
}

/// The answer to sealing for a caller without a binding: a wiring error.
pub(crate) fn unbound(what: &str) -> Problem {
    tracing::error!(
        what,
        "a token was sealed for a caller without an account or link"
    );
    Problem::core(CoreProblem::Internal)
}
