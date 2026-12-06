//! The blob storage contract: content-addressed, household-scoped bytes that modules
//! reference from their own objects (blob-storage design D1).

use std::fmt;

/// The BLAKE3 hash of a blob's content; its text form is 64 lowercase hex characters.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BlobHash([u8; 32]);

/// A string that is not 64 lowercase hex characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a blob hash is 64 lowercase hex characters")]
pub struct InvalidBlobHash;

impl BlobHash {
    /// The hash with these raw bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The raw bytes.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl std::str::FromStr for BlobHash {
    type Err = InvalidBlobHash;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        fn nibble(c: u8) -> Result<u8, InvalidBlobHash> {
            match c {
                b'0'..=b'9' => Ok(c - b'0'),
                b'a'..=b'f' => Ok(c - b'a' + 10),
                _ => Err(InvalidBlobHash),
            }
        }
        let s = s.as_bytes();
        if s.len() != 64 {
            return Err(InvalidBlobHash);
        }
        let mut bytes = [0; 32];
        for (byte, pair) in bytes.iter_mut().zip(s.chunks_exact(2)) {
            *byte = (nibble(pair[0])? << 4) | nibble(pair[1])?;
        }
        Ok(Self(bytes))
    }
}

impl fmt::Display for BlobHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for BlobHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BlobHash({self})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEX: &str = "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262";

    #[test]
    fn blob_hash_round_trips_lowercase_hex() {
        let hash: BlobHash = HEX.parse().unwrap();

        assert_eq!(hash.as_bytes()[0], 0xaf);
        assert_eq!(hash.as_bytes()[31], 0x62);
        assert_eq!(hash.to_string(), HEX);
        assert_eq!(BlobHash::from_bytes(*hash.as_bytes()), hash);
    }

    #[test]
    fn blob_hash_rejects_uppercase_short_and_non_hex() {
        let upper = HEX.to_uppercase();
        let short = &HEX[..63];
        let long = format!("{HEX}0");
        let non_hex = format!("g{}", &HEX[1..]);
        let multibyte = format!("é{}", &HEX[2..]);
        for bad in [upper.as_str(), short, &long, &non_hex, &multibyte, ""] {
            assert_eq!(bad.parse::<BlobHash>(), Err(InvalidBlobHash), "{bad}");
        }
    }
}
