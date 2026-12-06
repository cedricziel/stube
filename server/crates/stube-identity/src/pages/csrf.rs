//! CSRF tokens of session-bound forms (design.md §10): HMAC-SHA-256 of the
//! form's ID under the session's CSRF secret, compared in constant time. The
//! Origin check in front of every POST is the second line of defence.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

/// The token a form with ID `form` carries in a session with `secret`.
#[must_use]
pub fn token(secret: &[u8], form: &str) -> String {
    URL_SAFE_NO_PAD.encode(tag(secret, form))
}

/// Whether `presented` is the token of form `form` in a session with
/// `secret`.
#[must_use]
pub fn verify(secret: &[u8], form: &str, presented: &str) -> bool {
    let Ok(presented) = URL_SAFE_NO_PAD.decode(presented) else {
        return false;
    };
    tag(secret, form).ct_eq(&presented).into()
}

fn tag(secret: &[u8], form: &str) -> Vec<u8> {
    // HMAC accepts keys of any length.
    let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(secret)
        .unwrap_or_else(|_| unreachable!("HMAC takes keys of any length"));
    mac.update(form.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_binds_session_and_form() {
        let secret = [7u8; 32];
        let logout = token(&secret, "logout");
        assert!(verify(&secret, "logout", &logout));
        assert!(!verify(&secret, "consent", &logout));
        assert!(!verify(&[8u8; 32], "logout", &logout));
        assert!(!verify(&secret, "logout", ""));
        assert!(!verify(&secret, "logout", "not base64!"));
        assert!(!verify(&secret, "logout", &logout[..logout.len() - 1]));
    }
}
