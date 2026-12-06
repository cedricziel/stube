//! Opaque tokens (design.md §4): a kind prefix plus base64url of 32 random
//! bytes. Only their SHA-256 hash is stored; a presented token is found by its
//! hash and the stored hash is compared in constant time.

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

/// Random bytes in every opaque token.
const SECRET_LEN: usize = 32;
/// Length of the base64url (unpadded) encoding of [`SECRET_LEN`] bytes.
const ENCODED_LEN: usize = (SECRET_LEN * 4).div_ceil(3);

/// The kinds of prefixed opaque tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OpaqueKind {
    /// `stube_rt_`: refresh token.
    Refresh,
    /// `stube_pat_`: personal access token.
    PersonalAccess,
    /// `stube_app_`: app password.
    AppPassword,
    /// `stube_cs_`: client secret.
    ClientSecret,
    /// No prefix: session cookies, invitation, setup and recovery links and
    /// device codes (design.md §4).
    Bare,
}

impl OpaqueKind {
    /// The prefix every token of this kind starts with.
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Refresh => "stube_rt_",
            Self::PersonalAccess => "stube_pat_",
            Self::AppPassword => "stube_app_",
            Self::ClientSecret => "stube_cs_",
            Self::Bare => "",
        }
    }
}

/// The operating system's random number generator failed.
#[derive(Debug, thiserror::Error)]
#[error("the operating system's random number generator failed: {0}")]
pub struct RandomError(getrandom::Error);

/// Fills `dest` with operating-system randomness.
///
/// # Errors
///
/// [`RandomError`] when the operating system cannot supply randomness.
pub fn fill_random(dest: &mut [u8]) -> Result<(), RandomError> {
    getrandom::fill(dest).map_err(RandomError)
}

/// A prefixed opaque token. The value is wiped on drop and never shown by
/// `Debug`.
pub struct OpaqueToken {
    kind: OpaqueKind,
    value: Zeroizing<String>,
    hash: TokenHash,
}

impl fmt::Debug for OpaqueToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpaqueToken")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl OpaqueToken {
    /// Generates a token of `kind` from 256 bits of operating-system
    /// randomness.
    ///
    /// # Errors
    ///
    /// [`RandomError`] when the operating system cannot supply randomness.
    pub fn generate(kind: OpaqueKind) -> Result<Self, RandomError> {
        let mut bytes = Zeroizing::new([0u8; SECRET_LEN]);
        fill_random(bytes.as_mut_slice())?;
        let mut value = Zeroizing::new(String::with_capacity(kind.prefix().len() + ENCODED_LEN));
        value.push_str(kind.prefix());
        URL_SAFE_NO_PAD.encode_string(bytes.as_slice(), &mut value);
        Ok(Self::new(kind, value))
    }

    /// Parses a presented token of `kind`: the prefix followed by exactly 43
    /// canonical base64url characters. Anything else is `None`.
    #[must_use]
    pub fn parse(kind: OpaqueKind, presented: &str) -> Option<Self> {
        let body = presented.strip_prefix(kind.prefix())?;
        if body.len() != ENCODED_LEN {
            return None;
        }
        let mut bytes = Zeroizing::new([0u8; SECRET_LEN]);
        // Rejects foreign characters, padding and non-zero trailing bits, so
        // every secret has exactly one accepted spelling.
        match URL_SAFE_NO_PAD.decode_slice(body, bytes.as_mut_slice()) {
            Ok(SECRET_LEN) => Some(Self::new(kind, Zeroizing::new(presented.to_owned()))),
            _ => None,
        }
    }

    fn new(kind: OpaqueKind, value: Zeroizing<String>) -> Self {
        let hash = TokenHash(Sha256::digest(value.as_bytes()).into());
        Self { kind, value, hash }
    }

    /// The kind of this token.
    #[must_use]
    pub fn kind(&self) -> OpaqueKind {
        self.kind
    }

    /// The token as shown to its owner, once.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.value
    }

    /// The SHA-256 hash stored for, and looked up by, this token.
    #[must_use]
    pub fn hash(&self) -> TokenHash {
        self.hash
    }
}

/// The SHA-256 hash of an opaque token, the only form stored. Compare with
/// [`TokenHash::matches`], which runs in constant time.
#[derive(Clone, Copy)]
pub struct TokenHash([u8; 32]);

impl fmt::Debug for TokenHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("TokenHash(..)")
    }
}

impl TokenHash {
    /// Reads a stored hash; `None` unless it is 32 bytes.
    #[must_use]
    pub fn from_slice(bytes: &[u8]) -> Option<Self> {
        bytes.try_into().ok().map(Self)
    }

    /// The bytes to store or look up.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Whether the hash of a presented token equals this stored hash,
    /// compared in constant time.
    #[must_use]
    pub fn matches(&self, presented: &TokenHash) -> bool {
        self.0.ct_eq(&presented.0).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KINDS: [OpaqueKind; 5] = [
        OpaqueKind::Refresh,
        OpaqueKind::PersonalAccess,
        OpaqueKind::AppPassword,
        OpaqueKind::ClientSecret,
        OpaqueKind::Bare,
    ];

    #[test]
    fn token_has_prefix_and_256_bits() {
        let prefixes: Vec<_> = KINDS.iter().map(|k| k.prefix()).collect();
        assert_eq!(
            prefixes,
            ["stube_rt_", "stube_pat_", "stube_app_", "stube_cs_", ""]
        );
        for kind in KINDS {
            let a = OpaqueToken::generate(kind).unwrap();
            let b = OpaqueToken::generate(kind).unwrap();
            let body = a.expose().strip_prefix(kind.prefix()).unwrap();
            assert_eq!(body.len(), 43);
            assert_eq!(URL_SAFE_NO_PAD.decode(body).unwrap().len(), 32);
            assert_ne!(a.expose(), b.expose());
            assert!(!format!("{a:?}").contains(body), "Debug leaks the token");
            let parsed = OpaqueToken::parse(kind, a.expose()).unwrap();
            assert!(parsed.hash().matches(&a.hash()));
            assert!(!b.hash().matches(&a.hash()));
        }
    }

    #[test]
    fn parse_rejects_wrong_kind_and_malformed_bodies() {
        let token = OpaqueToken::generate(OpaqueKind::Refresh).unwrap();
        assert!(OpaqueToken::parse(OpaqueKind::PersonalAccess, token.expose()).is_none());
        let body = token.expose().strip_prefix("stube_rt_").unwrap();
        for bad in [
            String::from("stube_rt_"),
            format!("stube_rt_{}", &body[..42]),
            format!("stube_rt_{body}A"),
            format!("stube_rt_{}+", &body[..42]),
            format!("stube_rt_{}=", &body[..42]),
            // 43 chars whose last one carries non-zero padding bits.
            format!("stube_rt_{}B", "A".repeat(42)),
            format!(" {}", token.expose()),
        ] {
            assert!(
                OpaqueToken::parse(OpaqueKind::Refresh, &bad).is_none(),
                "{bad}"
            );
        }
    }

    #[test]
    fn hash_lookup_rejects_one_bit_change() {
        let token = OpaqueToken::generate(OpaqueKind::PersonalAccess).unwrap();
        let stored = token.hash();
        assert!(stored.matches(&token.hash()));

        let body = token.expose().strip_prefix("stube_pat_").unwrap();
        let mut bytes = URL_SAFE_NO_PAD.decode(body).unwrap();
        bytes[17] ^= 0x01;
        let flipped = format!("stube_pat_{}", URL_SAFE_NO_PAD.encode(&bytes));
        let presented = OpaqueToken::parse(OpaqueKind::PersonalAccess, &flipped).unwrap();
        assert_ne!(presented.hash().as_bytes(), stored.as_bytes());
        assert!(!stored.matches(&presented.hash()));

        let restored = TokenHash::from_slice(stored.as_bytes()).unwrap();
        assert!(restored.matches(&token.hash()));
        assert!(TokenHash::from_slice(&stored.as_bytes()[..31]).is_none());
    }
}
