//! TOTP authenticators (RFC 6238): SHA-1, 6 digits, 30 s steps, one step of
//! drift either way. A code is accepted only for a step later than the last
//! accepted one, so no code works twice.

use std::fmt;

use totp_rs::{Algorithm, Builder, Secret, Totp};
use zeroize::Zeroizing;

use crate::crypto::RandomError;

/// Secret length: 160 bits, as RFC 4226 recommends.
const SECRET_LEN: usize = 20;
const DIGITS: u8 = 6;
const STEP_SECS: u64 = 30;
const SKEW_STEPS: u16 = 1;

/// A TOTP shared secret. Wiped on drop and never shown by `Debug`.
#[derive(Clone)]
pub struct TotpSecret(Zeroizing<[u8; SECRET_LEN]>);

impl fmt::Debug for TotpSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TotpSecret([redacted])")
    }
}

impl TotpSecret {
    /// A fresh secret from operating-system randomness.
    ///
    /// # Errors
    ///
    /// [`RandomError`] when the operating system cannot supply randomness.
    pub fn generate() -> Result<Self, RandomError> {
        let mut bytes = Zeroizing::new([0u8; SECRET_LEN]);
        crate::crypto::fill_random(bytes.as_mut_slice())?;
        Ok(Self(bytes))
    }

    /// A secret read back from storage; `None` unless it has 20 bytes.
    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let bytes: [u8; SECRET_LEN] = bytes.try_into().ok()?;
        Some(Self(Zeroizing::new(bytes)))
    }

    /// A secret typed or pasted in base32; `None` unless it decodes to 20
    /// bytes.
    #[must_use]
    pub fn from_base32(encoded: &str) -> Option<Self> {
        let secret = Secret::try_from_base32(encoded.trim()).ok()?;
        Self::from_bytes(secret.as_ref())
    }

    /// The `otpauth://` provisioning URI authenticator apps scan, for
    /// `account` (a username: `a-z0-9._-` only) at `issuer` "Stube".
    #[must_use]
    pub fn provisioning_uri(&self, account: &str) -> String {
        format!(
            "otpauth://totp/Stube:{account}?secret={}&issuer=Stube&algorithm=SHA1&digits={DIGITS}&period={STEP_SECS}",
            self.to_base32()
        )
    }

    /// The raw secret, for sealing.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_slice()
    }

    /// The secret in base32, as authenticator apps accept it for manual entry.
    #[must_use]
    pub fn to_base32(&self) -> String {
        Secret::from(self.0.to_vec()).to_base32()
    }

    fn totp(&self) -> Totp {
        // The parameters are fixed and valid, so the compliant builder's
        // checks hold; `build_noncompliant` only skips them.
        Builder::new()
            .with_algorithm(Algorithm::SHA1)
            .with_digits(DIGITS)
            .with_skew(SKEW_STEPS)
            .with_step_duration(STEP_SECS)
            .with_secret(self.0.to_vec())
            .build_noncompliant()
    }

    /// The code for Unix time `unix`.
    #[must_use]
    pub fn code_at(&self, unix: u64) -> String {
        self.totp().generate(unix).to_string()
    }

    /// The step `code` belongs to when it is valid at Unix time `unix`
    /// (within one step either way) and its step is later than
    /// `last_step` (steps as stored, in a `bigint` column); `None` otherwise. The caller stores the returned step as
    /// the new `last_step` atomically with accepting the code.
    #[must_use]
    pub fn verify(&self, code: &str, unix: u64, last_step: i64) -> Option<i64> {
        if code.len() != usize::from(DIGITS) || !code.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        self.totp()
            .check(code, unix)
            .and_then(|step| i64::try_from(step).ok())
            .filter(|&step| step > last_step)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2027-01-15T08:00:00Z, the start of a step.
    const NOW: u64 = 1_800_000_000;

    #[test]
    fn same_step_code_rejected_twice() {
        let secret = TotpSecret::generate().unwrap();
        let code = secret.code_at(NOW);

        let step = secret.verify(&code, NOW, 0).unwrap();
        assert_eq!(step, i64::try_from(NOW / STEP_SECS).unwrap());
        // The caller records `step`; the same code is then refused, even
        // later in the same step or one step later.
        assert_eq!(secret.verify(&code, NOW + 10, step), None);
        assert_eq!(secret.verify(&code, NOW + STEP_SECS, step), None);
        // An older code is refused once a newer step was accepted.
        let next = secret.code_at(NOW + STEP_SECS);
        let next_step = secret.verify(&next, NOW + STEP_SECS, step).unwrap();
        assert_eq!(secret.verify(&code, NOW, next_step), None);
    }

    #[test]
    fn two_steps_drift_rejected() {
        let secret = TotpSecret::generate().unwrap();
        for drift in [-1i64, 0, 1] {
            let at = NOW.checked_add_signed(drift * 30).unwrap();
            assert!(
                secret.verify(&secret.code_at(at), NOW, 0).is_some(),
                "{drift}"
            );
        }
        for drift in [-2i64, 2] {
            let at = NOW.checked_add_signed(drift * 30).unwrap();
            assert_eq!(secret.verify(&secret.code_at(at), NOW, 0), None, "{drift}");
        }
    }

    #[test]
    fn matches_rfc_6238_vector() {
        // RFC 6238 appendix B, SHA-1 secret, truncated to 6 digits.
        let secret = TotpSecret::from_bytes(b"12345678901234567890").unwrap();
        assert_eq!(secret.code_at(59), "287082");
        assert_eq!(secret.code_at(1_111_111_109), "081804");
        assert_eq!(secret.to_base32(), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
    }

    #[test]
    fn malformed_codes_rejected() {
        let secret = TotpSecret::generate().unwrap();
        let code = secret.code_at(NOW);
        for bad in [
            "",
            "12345",
            "1234567",
            "12 456",
            "abcdef",
            &format!(" {code}"),
        ] {
            assert_eq!(secret.verify(bad, NOW, 0), None, "{bad:?}");
        }
        assert!(!format!("{secret:?}").contains(&secret.to_base32()));
    }
}
