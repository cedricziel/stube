//! The master key ring and the core's [`Sealer`] (design D10).
//!
//! Sealed format: `0x01 | key version (u32 BE) | nonce (24) |
//! XChaCha20-Poly1305(plaintext) with tag`. The master sealer authenticates
//! `purpose | 0x00 | context`; a derived key, `HKDF-SHA256(master[v],
//! purpose | 0x00 | context)` per retained version, authenticates the
//! caller's `aad`.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chacha20poly1305::aead::{Aead, Generate, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use stube_sdk::sealer::{DerivedKey, KeyOps, SealError, Sealer};
use zeroize::Zeroizing;

const FORMAT: u8 = 0x01;
const NONCE_LEN: usize = 24;
const HEADER_LEN: usize = 1 + 4 + NONCE_LEN;
const VERSION_LEN: usize = 4;

type Key = Zeroizing<[u8; 32]>;

/// The versioned master keys from the key file.
#[derive(Clone)]
pub struct KeyRing {
    keys: BTreeMap<u32, Key>,
}

impl fmt::Debug for KeyRing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyRing")
            .field("versions", &self.keys.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

/// The key file is malformed; the message never contains key material.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum KeyFileError {
    /// A line is not `<version>:<base64 of 32 bytes>`.
    #[error("line {line} of the key file is not `<version>:<base64 of 32 bytes>`")]
    MalformedLine {
        /// The 1-based line number.
        line: usize,
    },
    /// A version appears twice.
    #[error("key version {version} appears twice in the key file")]
    DuplicateVersion {
        /// The version.
        version: u32,
    },
    /// The file holds no key.
    #[error("the key file holds no key")]
    Empty,
}

impl KeyRing {
    /// Parses a key file: one `<version>:<base64 of 32 bytes>` per line;
    /// blank lines are ignored.
    ///
    /// # Errors
    ///
    /// [`KeyFileError`] naming the line, never its content.
    pub fn parse(text: &str) -> Result<Self, KeyFileError> {
        let mut keys = BTreeMap::new();
        for (index, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let malformed = KeyFileError::MalformedLine { line: index + 1 };
            let (version, encoded) = line.split_once(':').ok_or_else(|| malformed.clone())?;
            let version: u32 = version.parse().map_err(|_| malformed.clone())?;
            let bytes = Zeroizing::new(STANDARD.decode(encoded).map_err(|_| malformed.clone())?);
            let key: [u8; 32] = bytes.as_slice().try_into().map_err(|_| malformed)?;
            if keys.insert(version, Zeroizing::new(key)).is_some() {
                return Err(KeyFileError::DuplicateVersion { version });
            }
        }
        if keys.is_empty() {
            return Err(KeyFileError::Empty);
        }
        Ok(Self { keys })
    }

    /// A key file with one new random key as `version`.
    ///
    /// # Errors
    ///
    /// [`SealError::Failed`] when the system cannot provide randomness.
    pub fn generate(version: u32) -> Result<(Self, Zeroizing<String>), SealError> {
        let key = Zeroizing::new(<[u8; 32]>::try_generate().map_err(|_| SealError::Failed)?);
        let text = Zeroizing::new(format!("{version}:{}\n", STANDARD.encode(*key)));
        Ok((
            Self {
                keys: BTreeMap::from([(version, key)]),
            },
            text,
        ))
    }

    /// Every version in the file, ascending.
    #[must_use]
    pub fn versions(&self) -> Vec<u32> {
        self.keys.keys().copied().collect()
    }

    /// The HMAC-SHA256 key check of `version`: a tag of a fixed label under
    /// that key, recorded at first use.
    #[must_use]
    pub fn key_check(&self, version: u32) -> Option<Vec<u8>> {
        self.keys
            .get(&version)
            .map(|key| hmac_tag(key, b"stube key check"))
    }

    fn current(&self) -> (u32, &Key) {
        let (version, key) = self
            .keys
            .last_key_value()
            .unwrap_or_else(|| unreachable!("a key ring is never empty"));
        (*version, key)
    }
}

/// The core's [`Sealer`] over a [`KeyRing`].
#[derive(Debug, Clone)]
pub struct PgSealer {
    ring: Arc<KeyRing>,
}

impl PgSealer {
    /// A sealer over `ring`.
    #[must_use]
    pub fn new(ring: KeyRing) -> Self {
        Self {
            ring: Arc::new(ring),
        }
    }
}

impl Sealer for PgSealer {
    fn seal(&self, purpose: &str, context: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, SealError> {
        let (version, key) = self.ring.current();
        seal_with(version, key, &aad(purpose, context), plaintext)
    }

    fn open(&self, purpose: &str, context: &[u8], sealed: &[u8]) -> Result<Vec<u8>, SealError> {
        let version = envelope_version(sealed)?;
        let key = self
            .ring
            .keys
            .get(&version)
            .ok_or(SealError::RetiredKey(version))?;
        open_with(key, &aad(purpose, context), sealed)
    }

    fn derive(&self, purpose: &str, context: &[u8]) -> DerivedKey {
        let info = aad(purpose, context);
        let keys = self
            .ring
            .keys
            .iter()
            .map(|(version, master)| {
                let mut derived = Zeroizing::new([0u8; 32]);
                Hkdf::<Sha256>::new(None, master.as_slice())
                    .expand(&info, derived.as_mut_slice())
                    .unwrap_or_else(|_| unreachable!("32 bytes is a valid HKDF-SHA256 length"));
                (*version, derived)
            })
            .collect();
        DerivedKey::new(Arc::new(Derived { keys }))
    }
}

/// One derived key per retained master key version.
struct Derived {
    keys: BTreeMap<u32, Key>,
}

impl Derived {
    fn current(&self) -> (u32, &Key) {
        let (version, key) = self
            .keys
            .last_key_value()
            .unwrap_or_else(|| unreachable!("a key ring is never empty"));
        (*version, key)
    }
}

impl KeyOps for Derived {
    fn seal(&self, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, SealError> {
        let (version, key) = self.current();
        seal_with(version, key, aad, plaintext)
    }

    fn open(&self, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, SealError> {
        let version = envelope_version(sealed)?;
        let key = self
            .keys
            .get(&version)
            .ok_or(SealError::RetiredKey(version))?;
        open_with(key, aad, sealed)
    }

    fn mac(&self, data: &[u8]) -> Vec<u8> {
        let (version, key) = self.current();
        let mut tag = version.to_be_bytes().to_vec();
        tag.extend(hmac_tag(key, data));
        tag
    }

    fn verify_mac(&self, data: &[u8], tag: &[u8]) -> bool {
        let Some((version, mac)) = tag.split_first_chunk::<VERSION_LEN>() else {
            return false;
        };
        let Some(key) = self.keys.get(&u32::from_be_bytes(*version)) else {
            return false;
        };
        hmac(key).chain_update(data).verify_slice(mac).is_ok()
    }
}

/// `purpose | 0x00 | context`: unambiguous, since a purpose has no NUL.
fn aad(purpose: &str, context: &[u8]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(purpose.len() + 1 + context.len());
    aad.extend_from_slice(purpose.as_bytes());
    aad.push(0);
    aad.extend_from_slice(context);
    aad
}

fn seal_with(version: u32, key: &Key, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, SealError> {
    let nonce = <[u8; NONCE_LEN]>::try_generate().map_err(|_| SealError::Failed)?;
    let ciphertext = cipher(key)
        .encrypt(
            &XNonce::from(nonce),
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| SealError::Failed)?;
    let mut sealed = Vec::with_capacity(HEADER_LEN + ciphertext.len());
    sealed.push(FORMAT);
    sealed.extend_from_slice(&version.to_be_bytes());
    sealed.extend_from_slice(&nonce);
    sealed.extend(ciphertext);
    Ok(sealed)
}

fn envelope_version(sealed: &[u8]) -> Result<u32, SealError> {
    match sealed {
        [FORMAT, a, b, c, d, ..] if sealed.len() > HEADER_LEN => {
            Ok(u32::from_be_bytes([*a, *b, *c, *d]))
        }
        _ => Err(SealError::Invalid),
    }
}

fn open_with(key: &Key, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, SealError> {
    let nonce: [u8; NONCE_LEN] = sealed[1 + VERSION_LEN..HEADER_LEN]
        .try_into()
        .map_err(|_| SealError::Invalid)?;
    cipher(key)
        .decrypt(
            &XNonce::from(nonce),
            Payload {
                msg: &sealed[HEADER_LEN..],
                aad,
            },
        )
        .map_err(|_| SealError::Invalid)
}

fn cipher(key: &Key) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new(&(**key).into())
}

fn hmac(key: &Key) -> Hmac<Sha256> {
    <Hmac<Sha256> as KeyInit>::new_from_slice(key.as_slice())
        .unwrap_or_else(|_| unreachable!("HMAC accepts any key length"))
}

fn hmac_tag(key: &Key, data: &[u8]) -> Vec<u8> {
    hmac(key)
        .chain_update(data)
        .finalize()
        .into_bytes()
        .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_line(version: u32, byte: u8) -> String {
        format!("{version}:{}\n", STANDARD.encode([byte; 32]))
    }

    fn sealer(versions: &[(u32, u8)]) -> PgSealer {
        let text: String = versions.iter().map(|(v, b)| key_line(*v, *b)).collect();
        PgSealer::new(KeyRing::parse(&text).unwrap())
    }

    #[test]
    fn round_trip() {
        let ring = sealer(&[(1, 7)]);
        let sealed = ring.seal("stube/cursor/v1", b"ctx", b"secret").unwrap();
        assert_eq!(
            ring.open("stube/cursor/v1", b"ctx", &sealed).unwrap(),
            b"secret"
        );
        assert!(!sealed.windows(6).any(|w| w == b"secret"));
    }

    #[test]
    fn purpose_mismatch_fails() {
        let ring = sealer(&[(1, 7)]);
        let sealed = ring.seal("stube/cursor/v1", b"ctx", b"secret").unwrap();
        assert_eq!(
            ring.open("stube/idempotency/v1", b"ctx", &sealed),
            Err(SealError::Invalid)
        );
        assert_eq!(
            ring.open("stube/cursor/v1", b"other", &sealed),
            Err(SealError::Invalid)
        );
    }

    #[test]
    fn tampered_byte_fails() {
        let ring = sealer(&[(1, 7)]);
        let sealed = ring.seal("stube/cursor/v1", b"", b"secret").unwrap();
        for index in [HEADER_LEN - 1, HEADER_LEN, sealed.len() - 1] {
            let mut tampered = sealed.clone();
            tampered[index] ^= 1;
            assert_eq!(
                ring.open("stube/cursor/v1", b"", &tampered),
                Err(SealError::Invalid),
                "byte {index}"
            );
        }
        assert_eq!(
            ring.open("stube/cursor/v1", b"", &sealed[..10]),
            Err(SealError::Invalid)
        );
    }

    #[test]
    fn old_version_opens_new_version_seals() {
        let old = sealer(&[(1, 7)]).seal("p", b"", b"secret").unwrap();
        let rotated = sealer(&[(1, 7), (2, 9)]);

        assert_eq!(rotated.open("p", b"", &old).unwrap(), b"secret");
        let new = rotated.seal("p", b"", b"secret").unwrap();
        assert_eq!(envelope_version(&new), Ok(2));
    }

    #[test]
    fn removed_version_fails_naming_it() {
        let old = sealer(&[(1, 7)]).seal("p", b"", b"secret").unwrap();
        let err = sealer(&[(2, 9)]).open("p", b"", &old).unwrap_err();
        assert_eq!(err, SealError::RetiredKey(1));
        assert!(err.to_string().contains("version 1"));
    }

    #[test]
    fn derive_is_stable_and_context_bound() {
        let ring = sealer(&[(1, 7)]);
        let a = ring.derive("stube/idempotency/v1", b"abc");
        let again = ring.derive("stube/idempotency/v1", b"abc");
        let other = ring.derive("stube/idempotency/v1", b"abd");
        assert_eq!(a.mac(b"x"), again.mac(b"x"));
        assert_ne!(a.mac(b"x"), other.mac(b"x"));
    }

    #[test]
    fn derived_key_from_other_context_cannot_open() {
        let ring = sealer(&[(1, 7)]);
        let sealed = ring
            .derive("mcp/confirmation-state/v1", b"abc")
            .seal(b"", b"state")
            .unwrap();
        let other = ring.derive("mcp/confirmation-state/v1", b"abd");
        assert_eq!(other.open(b"", &sealed), Err(SealError::Invalid));
        let same = ring.derive("mcp/confirmation-state/v1", b"abc");
        assert_eq!(same.open(b"", &sealed).unwrap(), b"state");
    }

    #[test]
    fn derived_mac_verifies_only_same_data_and_purpose() {
        let ring = sealer(&[(1, 7)]);
        let audit = ring.derive("mcp.audit", b"");
        let tag = audit.mac(br#"{"q":"x"}"#);
        assert!(audit.verify_mac(br#"{"q":"x"}"#, &tag));
        assert!(!audit.verify_mac(br#"{"q":"y"}"#, &tag));
        assert_ne!(
            tag,
            ring.derive("stube/cursor/v1", b"").mac(br#"{"q":"x"}"#)
        );
        assert!(!audit.verify_mac(br#"{"q":"x"}"#, &tag[..10]));
    }

    #[test]
    fn derived_key_opens_value_sealed_before_rotation() {
        let sealed = sealer(&[(1, 7)])
            .derive("stube/idempotency/v1", b"abc")
            .seal(b"", b"reply")
            .unwrap();
        let rotated = sealer(&[(1, 7), (2, 9)]).derive("stube/idempotency/v1", b"abc");

        assert_eq!(rotated.open(b"", &sealed).unwrap(), b"reply");
        assert_eq!(
            envelope_version(&rotated.seal(b"", b"reply").unwrap()),
            Ok(2)
        );
    }

    #[test]
    fn derived_mac_from_old_version_verifies_after_rotation() {
        let tag = sealer(&[(1, 7)]).derive("mcp.audit", b"").mac(b"data");
        let rotated = sealer(&[(1, 7), (2, 9)]).derive("mcp.audit", b"");
        assert!(rotated.verify_mac(b"data", &tag));
        assert!(!rotated.verify_mac(b"other", &tag));
        assert_eq!(rotated.mac(b"data")[..VERSION_LEN], 2u32.to_be_bytes());
    }

    #[test]
    fn derived_key_fails_naming_retired_version() {
        let sealed = sealer(&[(1, 7)])
            .derive("stube/idempotency/v1", b"abc")
            .seal(b"", b"reply")
            .unwrap();
        let retired = sealer(&[(2, 9)]).derive("stube/idempotency/v1", b"abc");
        assert_eq!(retired.open(b"", &sealed), Err(SealError::RetiredKey(1)));
        let tag = sealer(&[(1, 7)]).derive("mcp.audit", b"").mac(b"data");
        assert!(
            !sealer(&[(2, 9)])
                .derive("mcp.audit", b"")
                .verify_mac(b"data", &tag)
        );
    }

    #[test]
    fn key_file_errors_name_the_line_not_the_key() {
        let short = format!("1:{}\n", STANDARD.encode([1u8; 16]));
        let err = KeyRing::parse(&format!("{}\n{short}", key_line(2, 3).trim())).unwrap_err();
        assert_eq!(err, KeyFileError::MalformedLine { line: 2 });
        assert!(!err.to_string().contains(&STANDARD.encode([1u8; 16])));
        assert_eq!(KeyRing::parse("\n\n").unwrap_err(), KeyFileError::Empty);
        let twice = format!("{}{}", key_line(1, 1), key_line(1, 2));
        assert_eq!(
            KeyRing::parse(&twice).unwrap_err(),
            KeyFileError::DuplicateVersion { version: 1 }
        );
        let (ring, text) = KeyRing::generate(1).unwrap();
        assert_eq!(
            KeyRing::parse(&text).unwrap().key_check(1),
            ring.key_check(1)
        );
    }
}
