//! Sealing secrets with the instance master key (design D10).
//!
//! The core provides the implementation; components get it as a service.
//! Sealed values are bound to their purpose and context, and keep opening
//! after the master key rotates until their key version is retired.

use std::fmt;
use std::sync::Arc;

/// Seals and opens values with the instance master key.
pub trait Sealer: Send + Sync {
    /// Seals `plaintext` for `purpose` and `context` with the newest key.
    ///
    /// # Errors
    ///
    /// [`SealError::Failed`] when no random nonce could be drawn.
    fn seal(&self, purpose: &str, context: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, SealError>;

    /// Opens a value sealed for the same `purpose` and `context`.
    ///
    /// # Errors
    ///
    /// [`SealError::RetiredKey`] when its key version left the key file,
    /// [`SealError::Invalid`] for any other value that does not open.
    fn open(&self, purpose: &str, context: &[u8], sealed: &[u8]) -> Result<Vec<u8>, SealError>;

    /// The key derived for `purpose` and `context` from every retained
    /// master key version.
    fn derive(&self, purpose: &str, context: &[u8]) -> DerivedKey;
}

/// The operations of a derived key; implemented by the core.
pub trait KeyOps: Send + Sync {
    /// Seals with the newest version; `aad` is authenticated, not encrypted.
    ///
    /// # Errors
    ///
    /// [`SealError::Failed`] when no random nonce could be drawn.
    fn seal(&self, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, SealError>;
    /// Opens with the version recorded in `sealed`.
    ///
    /// # Errors
    ///
    /// As [`Sealer::open`].
    fn open(&self, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, SealError>;
    /// A keyed hash of `data` under the newest version: version (u32,
    /// big-endian) followed by HMAC-SHA256.
    fn mac(&self, data: &[u8]) -> Vec<u8>;
    /// Whether `tag` is the keyed hash of `data`, under the version recorded
    /// in it; compared in constant time.
    fn verify_mac(&self, data: &[u8], tag: &[u8]) -> bool;
}

/// A key derived for one purpose and context, for every retained master key
/// version: sealing and new tags use the newest, opening and verification
/// the version recorded in the value.
#[derive(Clone)]
pub struct DerivedKey(Arc<dyn KeyOps>);

impl DerivedKey {
    /// Wraps the core's implementation; host only.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn new(ops: Arc<dyn KeyOps>) -> Self {
        Self(ops)
    }

    /// See [`KeyOps::seal`].
    ///
    /// # Errors
    ///
    /// [`SealError::Failed`] when no random nonce could be drawn.
    pub fn seal(&self, aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, SealError> {
        self.0.seal(aad, plaintext)
    }

    /// See [`KeyOps::open`].
    ///
    /// # Errors
    ///
    /// As [`Sealer::open`].
    pub fn open(&self, aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, SealError> {
        self.0.open(aad, sealed)
    }

    /// See [`KeyOps::mac`].
    #[must_use]
    pub fn mac(&self, data: &[u8]) -> Vec<u8> {
        self.0.mac(data)
    }

    /// See [`KeyOps::verify_mac`].
    #[must_use]
    pub fn verify_mac(&self, data: &[u8], tag: &[u8]) -> bool {
        self.0.verify_mac(data, tag)
    }
}

impl fmt::Debug for DerivedKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DerivedKey([redacted])")
    }
}

/// Sealing or opening failed; never carries the plaintext or key material.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SealError {
    /// The value was sealed with a key version no longer in the key file.
    #[error("the value was sealed with master key version {0}, which is no longer in the key file")]
    RetiredKey(u32),
    /// The value is malformed, was changed, or belongs to another purpose
    /// or context.
    #[error("the sealed value does not open")]
    Invalid,
    /// The system could not provide randomness.
    #[error("sealing failed")]
    Failed,
}
